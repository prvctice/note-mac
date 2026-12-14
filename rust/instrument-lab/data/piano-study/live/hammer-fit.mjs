// LIVE.md pass 6, step 2: the hammer's physical parameters fitted to the
// recordings' string partials, all 16 layers (hammer-data.mjs).
//
// The model is hammer-sim.mjs: a felt hammer (mass m, static stiffness K,
// exponent p, Stulov hysteresis eps with tau0 = 10 us) striking the key's own
// string (the tables' partial frequencies and decays, the unison's mass from
// a scale prior) at x0 (hammer-comb.mjs's law). A partial's level in a take
// is the simulation's mode amplitude times n (the force at the bridge) plus
// a free offset per partial, the same in every take (board, mics, the comb's
// exact depth): only the change with the strike is fitted, never the
// static spectrum.
//
// Every take (key, layer) has its own hammer speed: the reference was
// played by hand, and its layers are not evenly spaced key to key (C6:
// layers 7 and 8 alike, 9 a step up). The speeds' common scale is not
// identifiable (every speed times c and K times c^-(p-1) leave every
// contact the same shape, scaled: felt and string are homogeneous), so each
// key's mean log speed over its fitted layers is pinned to the layer law's
// (0.4 m/s at layer 1 to 5 m/s at 16, geometric) and K is relative to it.
//
// Held out: the Eb keys (never fitted; they use the laws) and layers 2, 6,
// 10, 14 (never fitted: each such take gets its speed from its own partials
// under 1 kHz only, and every partial above 1 kHz is a prediction).
//
// Loss per readable point: Huber (3 dB) on the residual after the partial's
// offset; a point above the model counts 0.3 (another sound can only add).
//
// usage: node hammer-fit.mjs key <midi> [phys|old]  -> p6/fit/<model>-<midi>.json
import fs from 'node:fs';
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { keyOf, partialsOf, LAYERS, HELD_LAYERS, TABLES } from './hammer-data.mjs';
export const TAU0 = 1e-5, DT = 4e-7;
// the felt's relaxation time a free parameter (FELT_TAU=1) or fixed at TAU0
const FIVE = process.env.FELT_TAU === '1';
export const OUT = decodeURIComponent(new URL('../../../../../artifacts/piano-live/p6/fit/', import.meta.url).pathname);
export const layerLaw = L => Math.log(0.4) + (L - 1) / 15 * Math.log(5 / 0.4);
const FIT = LAYERS.filter(l => !HELD_LAYERS.includes(l)).map(l => l - 1); // indices
const HELD = HELD_LAYERS.map(l => l - 1);
const U0 = FIT.reduce((a, i) => a + layerLaw(i + 1), 0) / FIT.length;
// strike position: the comb (hammer-comb.mjs) gives 0.121 from A0 to F3
// (0.1155-0.1245) and 0.1185-0.115 from C4 to F#4; above, too few partials
// show a null. Law: 0.121 to F#3, then falling 0.0005 per key.
export const x0Law = k => (k <= 54 ? 0.121 : Math.max(0.0625, 0.121 - 0.0005 * (k - 54)));
// priors (literature): hammer mass 10 g at A0 to 4 g at C8, exponent 2.3 to 3.5
export const mPrior = k => Math.log(10e-3 * 0.4 ** ((k - 21) / 87));
export const pPrior = k => 2.3 + 1.2 * (k - 21) / 87;

export function setup(k) {
  const ps = partialsOf(k);
  const use = ps.filter(p => FIT.filter(i => p.ok[i]).length >= 3 && FIT.some(i => i >= 10 && p.ok[i]));
  const N = Math.min(150, Math.max(12, Math.ceil(1.25 * (use.length ? use[use.length - 1].n : 10))));
  const s = stringOf(keyOf(k), N), u = unisonOf(k, s.f0);
  // a test of the unison's mass prior (pass 7): MS_SCALE multiplies it
  if (process.env.MS_SCALE) u.Ms *= +process.env.MS_SCALE;
  return { k, ps, use, N, s, u };
}
// pass 7, kind 'stulov': Stulov's measured hammers (Stulov 2009, eq. 9;
// key n = midi - 20; eps read linear in n, the printed n^2 passes 1 at
// n = 11) as the prior for every key, in the slow-loading limit of his law,
// F = Q0 [u^p + alpha d(u^p)/dt], alpha = eps tau0 / (1 - eps).
// x = [ln m (kg), ln Q0 (N/mm^p), p, ln alpha (s)].
export const stulovOf = k => { const n = k - 20, eps = 0.9894 + 8.8e-5 * n, tau = (2.72 - 0.02 * n + 9e-5 * n * n) * 1e-6;
  return [Math.log((11.074 - 0.074 * n + 1e-4 * n * n) * 1e-3), Math.log(183) + 0.045 * n, 3.7 + 0.015 * n, Math.log(eps * tau / (1 - eps))]; };
export const unpackS = (x, k) => ({ m: Math.exp(x[0]), p: x[2], K: Math.exp(x[1]) * 1e3 ** x[2], alpha: Math.exp(x[3]), x0: x0Law(k) });
const S_SD = [+(process.env.SD_M ?? 0.25), +(process.env.SD_Q ?? 0.7), +(process.env.SD_P ?? 0.4), +(process.env.SD_A ?? 0.5)];
const stulovPrior = (k, x) => { const c = stulovOf(k); return x.reduce((a, v, i) => a + ((v - c[i]) / S_SD[i]) ** 2, 0); };
export const unpack = (x, k) => ({ m: Math.exp(x[0]), K: Math.exp(x[1]), p: x[2], eps: 0.95 / (1 + Math.exp(-x[3])), tau0: x.length > 4 ? Math.exp(x[4]) : TAU0, x0: x0Law(k) });
// one take's partial levels (dB, by partial index of st.use)
export function takeDb(st, kind, th, u) {
  if (kind === 'stulov') {
    const r = simulate({ f: st.s.f, t60: st.s.t60, Ms: st.u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, alpha: th.alpha, v0: Math.exp(u), dt: DT, keepForce: false, account: false });
    return st.use.map(p => (p.n <= st.N ? 20 * Math.log10(p.n * r.amp[p.n - 1] + 1e-300) : NaN));
  }
  if (kind === 'phys') {
    const r = simulate({ f: st.s.f, t60: st.s.t60, Ms: st.u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, eps: th.eps, tau0: th.tau0, v0: Math.exp(u), dt: DT, keepForce: false, account: false });
    return st.use.map(p => (p.n <= st.N ? 20 * Math.log10(p.n * r.amp[p.n - 1] + 1e-300) : NaN));
  }
  // pass 4's law: u is the impulse G (dB); T = T0 10^(-alpha G / 20); q
  const S = (hz, T) => -10 * th.q * Math.log10(1 + (2 * Math.PI * hz * T) ** 2);
  const T = th.T0 * 10 ** (-th.alpha * u / 20);
  return st.use.map(p => u + S(p.hz, T) - S(p.hz, th.T0));
}
const huber = (e, c = 3) => (Math.abs(e) < c ? 0.5 * e * e : c * (Math.abs(e) - 0.5 * c));
const pow10 = x => 10 ** (x / 10);
// Per partial, from the fitted takes: the offset A (board, mics) and a flat
// level C (the soft takes' sound at the partial that does not grow with the
// strike, LIVE.md pass 6): a take's prediction is
// 10 log10(10^((D + A)/10) + 10^(C/10)). C is searched on a grid from 14 dB
// under the partial's softest reading to 2 dB over it (or absent), A by a
// golden search; Huber loss. Then the loss over `layers`.
function partialFit(p, Dj, L) {
  const ys = L.map(i => p.y[i]), lo = Math.min(...ys);
  const ds = L.map(i => p.y[i] - Dj[i]); const a0 = ds.reduce((s, b) => s + b, 0) / ds.length;
  let best = null;
  for (const C of [-Infinity, ...Array.from({ length: 17 }, (_, i) => lo - 14 + i)]) {
    const cost = A => { let c = 0; for (const i of L) { const pr = 10 * Math.log10(pow10(Dj[i] + A) + pow10(C)); c += huber(p.y[i] - pr); } return c; };
    let a = -40 + a0, b = 40 + a0; const g = 0.618;
    let x1 = b - g * (b - a), x2 = a + g * (b - a), f1 = cost(x1), f2 = cost(x2);
    for (let it = 0; it < 30; it++) { if (f1 < f2) { b = x2; x2 = x1; f2 = f1; x1 = b - g * (b - a); f1 = cost(x1); } else { a = x1; x1 = x2; f1 = f2; x2 = a + g * (b - a); f2 = cost(x2); } }
    const A = f1 < f2 ? x1 : x2, f = Math.min(f1, f2);
    if (!best || f < best.f - 1e-9) best = { A, C, f };
  }
  return best;
}
export function score(st, D, layers = FIT, only = null) {
  let loss = 0, ss = 0, cnt = 0; const A = [], C = [], resid = [];
  st.use.forEach((p, j) => {
    const L = FIT.filter(i => p.ok[i] && isFinite(D[i][j]));
    if (L.length < 3) { A.push(NaN); C.push(NaN); return; }
    const Dj = D.map(d => (d ? d[j] : NaN));
    const pf = partialFit(p, Dj, L); A.push(pf.A); C.push(pf.C);
    for (const i of layers) {
      if (!p.ok[i] || !isFinite(D[i][j]) || (only && !only(p))) continue;
      const e = p.y[i] - 10 * Math.log10(pow10(D[i][j] + pf.A) + pow10(pf.C));
      loss += huber(e); ss += e * e; cnt++; resid.push([p.n, Math.round(p.hz), i + 1, +e.toFixed(2)]);
    }
  });
  return { loss, rms: Math.sqrt(ss / Math.max(cnt, 1)), n: cnt, A, C, resid };
}
export function nelder(f, x0, step, iters = 120) {
  const n = x0.length; let S = [x0.slice()]; for (let i = 0; i < n; i++) { const x = x0.slice(); x[i] += step[i]; S.push(x); }
  let F = S.map(f);
  for (let it = 0; it < iters; it++) {
    const o = F.map((v, i) => i).sort((a, b) => F[a] - F[b]); S = o.map(i => S[i]); F = o.map(i => F[i]);
    const c = Array(n).fill(0); for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) c[j] += S[i][j] / n;
    const at = t => c.map((v, j) => v + t * (S[n][j] - v));
    const xr = at(-1), fr = f(xr);
    if (fr < F[0]) { const xe = at(-2), fe = f(xe); if (fe < fr) { S[n] = xe; F[n] = fe; } else { S[n] = xr; F[n] = fr; } }
    else if (fr < F[n - 1]) { S[n] = xr; F[n] = fr; }
    else { const xc = at(0.5), fc = f(xc); if (fc < F[n]) { S[n] = xc; F[n] = fc; } else { for (let i = 1; i <= n; i++) { S[i] = S[i].map((v, j) => S[0][j] + 0.5 * (v - S[0][j])); F[i] = f(S[i]); } } }
  }
  const b = F.indexOf(Math.min(...F)); return { x: S[b], f: F[b] };
}
function golden(f, a, b, n = 14) {
  const g = (Math.sqrt(5) - 1) / 2; let c = b - g * (b - a), d = a + g * (b - a), fc = f(c), fd = f(d);
  for (let i = 0; i < n; i++) { if (fc < fd) { b = d; d = c; fd = fc; c = b - g * (b - a); fc = f(c); } else { a = c; c = d; fc = fd; d = a + g * (b - a); fd = f(d); } }
  return fc < fd ? c : d;
}
// the per-key physical prior
const P_SD = +(process.env.P_SD ?? 1.0), P_MAX = +(process.env.P_MAX ?? 5);
const physPrior = (k, x) => ((x[0] - mPrior(k)) / 0.35) ** 2 + ((x[2] - pPrior(k)) / P_SD) ** 2 + (x[3] / 3) ** 2 + (x.length > 4 ? ((x[4] - Math.log(1e-4)) / 2.5) ** 2 : 0);
const SPEED_SD = +(process.env.SPEED_SD ?? 0.35);
export function fitKey(k, kind, opts = {}) {
  const st = setup(k);
  const stu = kind === 'stulov', phys = kind === 'phys' || stu;
  let x = opts.x ?? (phys ? null : [Math.log(1e-4), 1.0, 3]);
  const th = y => (stu ? unpackS(y, k) : phys ? unpack(y, k) : { T0: Math.exp(y[0]), alpha: y[1], q: y[2] });
  // speeds: physical log m/s; old law: impulse dB, start from the layer law (dB of speed)
  let u = opts.u ? opts.u.slice() : LAYERS.map(L => (phys ? layerLaw(L) : 20 * (layerLaw(L) - U0) / Math.LN10));
  const prior = y => (opts.prior ? opts.prior(y) : stu ? stulovPrior(k, y) : phys ? physPrior(k, y) : 0);
  const bad = y => (stu ? (y[2] < 2 || y[2] > 7 || y[0] < Math.log(2e-3) || y[0] > Math.log(20e-3) || y[3] < Math.log(1e-5) || y[3] > Math.log(5e-3)) : phys ? ((y.length > 4 && (y[4] < Math.log(1e-6) || y[4] > Math.log(5e-3))) || y[2] < 1.5 || y[2] > P_MAX || y[0] < Math.log(1e-3) || y[0] > Math.log(40e-3)) : (y[1] < 0 || y[1] > 4 || y[2] < 0.5 || y[2] > 12));
  let D = null;
  const fitCost = y => { if (bad(y)) return 1e12; const t = th(y); const DD = LAYERS.map((L, i) => (FIT.includes(i) ? takeDb(st, kind, t, u[i]) : null)); return score(st, DD).loss / 4 + prior(y); };
  if (!x && stu) x = nelder(fitCost, stulovOf(k), [0.15, 0.6, 0.3, 0.5], 60).x;
  if (!x) { let best = null; for (const lk of [8, 9.5, 11]) { const r = nelder(fitCost, [mPrior(k), lk * Math.LN10 + (process.env.P0 ? (+process.env.P0 - pPrior(k)) * Math.log(1e-3) * -1 : 0), process.env.P0 ? +process.env.P0 : pPrior(k), 0, ...(FIVE ? [Math.log(1e-4)] : [])], [0.3, 1.2, 0.3, 1, ...(FIVE ? [1.5] : [])], FIVE ? 45 : 35); if (!best || r.f < best.f) best = r; } x = best.x; }
  const rounds = opts.rounds ?? 4;
  for (let round = 0; round < rounds; round++) {
    // speeds of the fitted takes, one at a time
    const t = th(x);
    D = LAYERS.map((L, i) => (FIT.includes(i) ? takeDb(st, kind, t, u[i]) : null));
    for (const i of opts.u ? [] : FIT) {
      const law = phys ? layerLaw(i + 1) : u[i];
      const span = phys ? 0.8 : 12;
      if (!opts.u) u[i] = golden(v => { const save = D[i]; D[i] = takeDb(st, kind, t, v); const c = score(st, D).loss / 4 + (phys ? ((v - law) / SPEED_SD) ** 2 : 0); D[i] = save; return c; }, u[i] - span, u[i] + span, 12);
      D[i] = takeDb(st, kind, t, u[i]);
    }
    if (opts.u) { /* speeds given: the velocity map alone */ }
    else if (stu) { /* the measured hammer's stiffness sets the speeds' scale */ }
    else if (phys) { const mu = FIT.reduce((a, i) => a + u[i], 0) / FIT.length; u = u.map(v => v - mu + U0); }
    else { const mu = FIT.reduce((a, i) => a + u[i], 0) / FIT.length; u = u.map(v => v - mu); }
    if (!opts.fixed) x = nelder(fitCost, x, stu ? [0.1, 0.4, 0.2, 0.3] : phys ? [0.15, 0.5, 0.15, 0.6, ...(x.length > 4 ? [0.6] : [])] : [0.3, 0.2, 0.5], 50).x;
  }
  const t = th(x);
  D = LAYERS.map((L, i) => (FIT.includes(i) ? takeDb(st, kind, t, u[i]) : null));
  const fitSc = score(st, D);
  // held-out layers: speed from their low partials, every partial above
  // both 2 kHz and those predicted
  const lowHzOf = {};
  for (const i of HELD) {
    // its speed from its own low partials: under 1 kHz, or its lowest two it reads
    const low = st.use.filter(p => p.ok[i]).map(p => p.hz);
    const lowHz = Math.max(1000, (low[1] ?? low[0] ?? 0) + 1);
    lowHzOf[i] = lowHz;
    if (!opts.u) u[i] = golden(v => { const save = D[i]; D[i] = takeDb(st, kind, t, v); const c = score(st, D, [i], p => p.hz < lowHz).loss; D[i] = save; return c; }, phys ? Math.log(0.15) : -40, phys ? Math.log(9) : 25, 18);
    D[i] = takeDb(st, kind, t, u[i]);
  }
  const heldParts = HELD.map(i => score(st, D, [i], p => p.hz >= Math.max(2000, lowHzOf[i])));
  const hn = heldParts.reduce((a, h) => a + h.n, 0);
  const heldSc = { n: hn, rms: Math.sqrt(heldParts.reduce((a, h) => a + h.rms ** 2 * h.n, 0) / Math.max(1, hn)), resid: heldParts.flatMap(h => h.resid) };
  const hiFit = score(st, D, FIT, p => p.hz >= 2000);
  return { k, kind, x, th: t, speeds: u, fit: { rms: fitSc.rms, n: fitSc.n, loss: fitSc.loss }, fitHi: { rms: hiFit.rms, n: hiFit.n }, heldLayers: { rms: heldSc.rms, n: heldSc.n }, A: fitSc.A, C: fitSc.C, use: st.use.map(p => [p.n, p.hz]), resid: [...fitSc.resid.map(r => [...r, 0]), ...heldSc.resid.map(r => [...r, 1])] };
}

if (process.argv[1]?.endsWith('hammer-fit.mjs') && process.argv[2] === 'key') {
  const k = +process.argv[3], kind = process.argv[4] ?? 'phys';
  fs.mkdirSync(OUT, { recursive: true });
  const t0 = Date.now(); const r = fitKey(k, kind);
  fs.writeFileSync(OUT + `${kind}${FIVE ? "t" : ""}${process.env.TAG ?? ""}-${k}.json`, JSON.stringify(r));
  const th = r.th;
  console.log(`${kind} ${k}: ` + (kind === 'stulov' ? `m ${(th.m * 1e3).toFixed(2)} g Q0 ${(th.K / 1e3 ** th.p).toFixed(0)} N/mm^p p ${th.p.toFixed(2)} alpha ${(th.alpha * 1e3).toFixed(3)} ms` : kind === 'phys' ? `m ${(th.m * 1e3).toFixed(2)} g K ${th.K.toExponential(2)} p ${th.p.toFixed(2)} eps ${th.eps.toFixed(2)} tau0 ${(th.tau0 * 1e6).toFixed(0)} us` : `T0 ${(th.T0 * 1e6).toFixed(0)} us alpha ${th.alpha.toFixed(2)} q ${th.q.toFixed(2)}`) + ` | fit ${r.fit.rms.toFixed(2)} dB (${r.fit.n}), \>2k ${r.fitHi.rms.toFixed(2)} | held layers >2k ${r.heldLayers.rms.toFixed(2)} dB (${r.heldLayers.n}) | ${((Date.now() - t0) / 1000).toFixed(0)} s`);
}
