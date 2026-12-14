// LIVE.md pass 4, problem 8: the hammer's contact law, fitted on the
// recordings' third-octave band energies 20-150 ms after the strike
// (hammer-bands.json: per sampled key and layer 3/7/11/15, 28 bands from
// 31 Hz, both channels' power, dB; measured from the FLACs). A band is
// read only where it stands 10 dB over the same recording's own floor
// (hammer-floors.json: the band in the 130 ms ending 0.7 s before the
// file's end), up to 16 kHz: the soft layers' high bands sit at their
// floor, and a fit that reads them there finds too little growth, one that
// drops every weak band (pass 4's first try, "within 50 dB of the
// strongest") never sees how the loud layers' top grows.
//
// Model, per key: L[band, layer] = c[band] + G + S(f T) - S(f T_ref), with
//   G = slope (v - v_ref)                      the impulse's gain
//   T = T_ref 10^(-alpha G / 20)               the felt's contact time
//   S(x) = -10 q log10(1 + (2 pi x)^2)         the pulse's spectrum
// c[band] free (the key's static spectrum: comb, string, board, mics).
// alpha and q are one hammer's (global): a grid on the fitted keys picks
// q 3 (the raised cosine's f^-3 far above its corner, the knock's pulse),
// alpha 1.2 (band rms 2.58 dB; q 4 / alpha 0.8 2.58; q 6 / alpha 1 2.87;
// the old slope + brightness form 3.70).
// slope and ln T_ref per key are hierarchical: a quadratic law over the
// fitted keys, each key's own values shrunk toward it with prior widths
// tau (1.5 dB per unit velocity, 0.15 in ln T), chosen by the held-out
// keys (band shape rms 3.01 dB; tau 0.5/0.05 3.36, unshrunk 3.67; the
// shipped law 6.38). Held-out (Eb) keys are never fitted.
//
// usage: node hammer-contact-fit.mjs > hammer-contact.json
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
const here = fileURLToPath(new URL('.', import.meta.url));
const R = JSON.parse(fs.readFileSync(here + 'hammer-bands.json'));
const FL = JSON.parse(fs.readFileSync(here + 'hammer-floors.json'));
const CENTRES = [...Array(28)].map((_, i) => 31.25 * 2 ** (i / 3));
const VREF = 0.5625, Q = 3, AL = 1.2, SIG = 1.4, TAU_S = 1.5, TAU_T = 0.15;
const S = x => -10 * Q * Math.log10(1 + x * x);
const held = k => k % 12 === 3;
function bandPts(k, span = 80) {
  const f0 = 440 * 2 ** ((k - 69) / 12), pts = [];
  for (const L of [3, 7, 11, 15]) {
    const b = R[k][L], top = Math.max(...b);
    b.forEach((y, i) => { const hz = CENTRES[i]; if (hz < f0 * 0.8 || hz > 16000 || y < top - span || y < FL[k][L][i] + 10) return; pts.push({ n: i, hz, l: L, y }); });
  }
  const cnt = {}; for (const p of pts) cnt[p.n] = (cnt[p.n] ?? 0) + 1;
  return pts.filter(p => cnt[p.n] >= 2);
}
const model = (s, lt) => pt => { const v = pt.l / 16, G = s * (v - VREF), T = Math.exp(lt - AL * G / 20 * Math.LN10), T0 = Math.exp(lt); return G + S(2 * Math.PI * pt.hz * T) - S(2 * Math.PI * pt.hz * T0); };
function sse(pts, m, w) {
  const mm = pts.map(m), sc = {}, sw = {};
  pts.forEach((p, i) => { sc[p.n] = (sc[p.n] ?? 0) + w[i] * (p.y - mm[i]); sw[p.n] = (sw[p.n] ?? 0) + w[i]; });
  let e = 0; pts.forEach((p, i) => { e += w[i] * (p.y - mm[i] - sc[p.n] / sw[p.n]) ** 2; });
  return { e, c: Object.fromEntries(Object.keys(sc).map(n => [n, sc[n] / sw[n]])), mm };
}
function fitKey(pts, prior) {
  let w = pts.map(() => 1), best = { s: prior ? prior.s : 12, lt: prior ? prior.lt : Math.log(5e-5) };
  const cost = (s, lt) => sse(pts, model(s, lt), w).e / (SIG * SIG) + (prior ? ((s - prior.s) / TAU_S) ** 2 + ((lt - prior.lt) / TAU_T) ** 2 : 0);
  for (let round = 0; round < 3; round++) {
    let be = Infinity;
    for (let i = 0; i < 25; i++) { const lt = Math.log(5e-6 * 10 ** (i / 8)); for (const s of [4, 8, 12, 16, 20, 26]) { const e = cost(s, lt); if (e < be) { be = e; best = { s, lt }; } } }
    for (let it = 0; it < 200; it++) {
      let moved = false;
      for (const [ds, dl] of [[1, 0], [-1, 0], [0, 0.1], [0, -0.1], [0.2, 0], [-0.2, 0], [0, 0.02], [0, -0.02], [0.05, 0], [-0.05, 0], [0, 0.005], [0, -0.005]]) {
        const e = cost(best.s + ds, best.lt + dl); if (e < be) { be = e; best = { s: best.s + ds, lt: best.lt + dl }; moved = true; }
      }
      if (!moved) break;
    }
    const { c, mm } = sse(pts, model(best.s, best.lt), w);
    w = pts.map((p, i) => { const r = Math.abs(p.y - mm[i] - c[p.n]); return r < 3 ? 1 : 3 / r; });
  }
  return best;
}
function polyLaw(keys, vals, deg = 2) {
  const X = keys.map(k => (k - 64) / 24), m = deg + 1, A = [...Array(m)].map(() => Array(m).fill(0)), b = Array(m).fill(0);
  X.forEach((x, i) => { const r = [...Array(m)].map((_, j) => x ** j); for (let a = 0; a < m; a++) { b[a] += r[a] * vals[i]; for (let c = 0; c < m; c++) A[a][c] += r[a] * r[c]; } });
  for (let i = 0; i < m; i++) {
    let p = i; for (let r = i + 1; r < m; r++) if (Math.abs(A[r][i]) > Math.abs(A[p][i])) p = r;
    [A[i], A[p]] = [A[p], A[i]]; [b[i], b[p]] = [b[p], b[i]];
    for (let r = 0; r < m; r++) { if (r === i) continue; const f = A[r][i] / A[i][i]; for (let c = i; c < m; c++) A[r][c] -= f * A[i][c]; b[r] -= f * b[i]; }
  }
  const co = b.map((v, i) => v / A[i][i]);
  return k => { const x = (k - 64) / 24; return co.reduce((s, c, j) => s + c * x ** j, 0); };
}
const fitKeys = Object.keys(R).map(Number).filter(k => !held(k) && k <= 105);
let per = Object.fromEntries(fitKeys.map(k => [k, fitKey(bandPts(k), null)]));
let lawS, lawT;
for (let it = 0; it < 6; it++) {
  lawS = polyLaw(fitKeys, fitKeys.map(k => per[k].s));
  lawT = polyLaw(fitKeys, fitKeys.map(k => per[k].lt));
  per = Object.fromEntries(fitKeys.map(k => [k, fitKey(bandPts(k), { s: lawS(k), lt: lawT(k) })]));
}
const r = (x, d) => Number(x.toFixed(d));
const out = { q: Q, alpha: AL, tau: [TAU_S, TAU_T], own: {}, law: {} };
for (const k of fitKeys) out.own[k] = { slope: r(per[k].s, 3), contact_s: r(Math.exp(per[k].lt), 9) };
for (let k = 21; k <= 108; k++) out.law[k] = { slope: r(lawS(k), 3), contact_s: r(Math.exp(lawT(k)), 9) };
console.log(JSON.stringify(out, null, 1));
