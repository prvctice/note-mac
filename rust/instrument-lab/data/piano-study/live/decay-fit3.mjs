// LIVE.md pass 10, A (the next refit): three components per partial, per
// microphone, each parameterised by its SHARE of the partial's energy.
//
// The pass-10 three-component fit (decay-fit.mjs pass 2b) let a fast
// component's amplitude ratio and rate trade freely: a large, very fast
// component fitted the first frames and broke the level match at C3, Gb3,
// A5, C6, A6. Here each component i (field amplitude a_i, rate s_i, power
// a_i^2 e^{-2 s_i t}) carries the share of the partial's whole energy it
// holds, w_i = (a_i^2 / 2 s_i) / sum_j (a_j^2 / 2 s_j), so a fast component
// that holds little energy cannot grow its amplitude to fit a few frames
// without the share saying so; the shares are what the level match sees.
//
// Model per channel c (the engine plays the two microphones):
//   field_c(t) = a1 e^{-s1 t} + a2_c e^{-s2 t + i(2 pi d2 t + p2_c)} + a3_c e^{-s3 t + i(2 pi d3 t + p3_c)}
//   P_c(t) = A_{c,L} |field_c(t)|^2 + N_{c,L}
// Shared (the string's): s1, s2, s3, d2, d3. Per channel: the shares
// (w2_c, w3_c as logits against component 1) and phases p2_c, p3_c. Per
// take and channel: the level A (profiled) and the floor N (measured).
// Start: the key's existing fit (decay-fit.json: its three components where
// BIC chose them, else the per-mic two-component fit plus a fast third).
// Kept only where it pays for itself against the per-mic two-component fit
// by BIC over every frame of both channels.
// A9: each channel's starting level at layer 9 (component 1's field, dB),
// from the same fit: decay-apply --fit3-levels sets the partial's level
// from it, so amplitudes and rates come from one fit (no separate re-match).
// WINDOWED (default; NO_WINDOW=1 for the old point model): a frame's band
// power is the model's power averaged under the frame's window (Hann^2,
// the frame length decay-fit.mjs uses at this key), not its value at the
// frame's centre. Each pair of components i, j contributes
// a_i a_j e^{-(s_i+s_j) t} Re[e^{i(w_i-w_j) t + i(p_i-p_j)} W(s_i+s_j, w_i-w_j)],
// W(alpha, w) = sum_n h_n^2 e^{(-alpha + i w) tau_n} / sum_n h_n^2. A
// component with T60 0.1 s read at its frame centre is about 12 dB too
// strong at 85 ms frames; that is what made levels taken from the point fit
// inconsistent with the render.
// EARLY BOUND (default; NO_EARLY=1 to drop it): the fit's frames start 30
// ms after the strike (the knock gated out), so a component faster than the
// first frame can be extrapolated to any level at the strike (at A2 one
// with T60 0.1 s took 99 % of the fundamental's energy). The recording does
// say what is there in its first milliseconds: each partial's band power in
// one 1024-sample frame from the strike (knock included). The model's power
// in that frame (windowed) may not exceed it by more than 3 dB: each take's
// excess (dB) is penalised squared, as a frame's error is. Only an upper
// bound: the knock may add to the recording, never to the model.
// usage: node decay-fit3.mjs [keys] -> decay-fit3.json (merged)
import fs from 'node:fs';
import { keyData, cost, nelder, earlyBands } from './decay-fit.mjs';
import { partialsOf } from './harm.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const F2 = JSON.parse(fs.readFileSync(here + 'decay-fit.json'));
const OUTF = here + (process.env.NO_WINDOW ? 'decay-fit3.json' : process.env.NO_EARLY ? 'decay-fit3w.json' : 'decay-fit3e.json');
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const REF = here + '../../../../../artifacts/piano-live/ref16/';
// y = [ls1, ls2, ls3, d2, d3, lw2L, lw3L, p2L, p3L, lw2R, lw3R, p2R, p3R]
// -> the shape3 vector for channel c: [ls1, ls2, ls3, ln r2, ln r3, d2, d3, p2, p3]
export function toShape(y, c) {
  const [l1, l2, l3, d2, d3] = y, o = 5 + 4 * c, lw2 = y[o], lw3 = y[o + 1];
  // shares w1 : w2 : w3 = 1 : e^lw2 : e^lw3; a_i^2 = 2 s_i w_i
  const s = [l1, l2, l3].map(Math.exp), w = [1, Math.exp(lw2), Math.exp(lw3)], a = w.map((wi, i) => Math.sqrt(2 * s[i] * wi));
  return [l1, l2, l3, Math.log(a[1] / a[0]), Math.log(a[2] / a[0]), d2, d3, y[o + 2], y[o + 3]];
}
// the frame window (Hann^2 over NFFT samples at 48 kHz, as takeBands)
const frameFor = sp => (sp >= 900 ? 1024 : sp >= 450 ? 2048 : 4096);
function windowTaus(nfft) { const K = 64, tau = [], w = []; for (let k = 0; k < K; k++) { const i = (k + 0.5) * nfft / K, h = 0.5 - 0.5 * Math.cos(2 * Math.PI * i / nfft); tau.push((i - nfft / 2) / 48000); w.push(h * h); } const sw = w.reduce((a, b) => a + b, 0); return { tau, w: w.map(v => v / sw) }; }
export function windowedShape(nfft) {
  const { tau, w } = windowTaus(nfft);
  return (x, t) => {
    const [l1, l2, l3, lr2, lr3, d2, d3, p2, p3] = x, s = [l1, l2, l3].map(Math.exp), a = [1, Math.exp(lr2), Math.exp(lr3)], om = [0, 2 * Math.PI * d2, 2 * Math.PI * d3], ph = [0, p2, p3];
    // pair factors W (complex) once per x
    const W = []; for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) { const al = s[i] + s[j], dw = om[i] - om[j]; let re = 0, im = 0; for (let k = 0; k < tau.length; k++) { const e = w[k] * Math.exp(-al * tau[k]); re += e * Math.cos(dw * tau[k]); im += e * Math.sin(dw * tau[k]); } W.push([re, im]); }
    const g = new Float64Array(t.length);
    for (let q = 0; q < t.length; q++) { let v = 0; for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) { const [wr, wi] = W[i * 3 + j], arg = (om[i] - om[j]) * t[q] + ph[i] - ph[j], m = a[i] * a[j] * Math.exp(-(s[i] + s[j]) * t[q]); v += m * (Math.cos(arg) * wr - Math.sin(arg) * wi); } g[q] = Math.max(v, 1e-30); }
    return g;
  };
}
export const shares = (y, c) => { const o = 5 + 4 * c, w = [1, Math.exp(y[o]), Math.exp(y[o + 1])], t = w[0] + w[1] + w[2]; return w.map(v => v / t); };
const valid = y => y.slice(0, 3).every(v => Math.exp(v) > 1e-3 && Math.exp(v) < 300) && Math.abs(y[3]) < 10 && Math.abs(y[4]) < 10 && [5, 6, 9, 10].every(i => y[i] > -12 && y[i] < 8);
if (process.argv[1]?.endsWith('decay-fit3.mjs')) {
  const keys = process.argv[2] ? process.argv[2].split(',').map(Number) : Object.keys(F2).map(Number).filter(k => k >= 45 && k < 108).sort((a, b) => a - b);
  const out = fs.existsSync(OUTF) ? JSON.parse(fs.readFileSync(OUTF)) : {};
  for (const k of keys) {
    const t0 = Date.now(), parts = keyData(k).filter(p => p.data.length >= 3), prev = new Map(F2[k].partials.map(q => [q.n, q]));
    const nm = names[k % 12] + (Math.floor(k / 12) - 1), psAll = partialsOf(k).filter(p => p.hz < 16000);
    const early = process.env.NO_EARLY ? null : Array.from({ length: 16 }, (_, L) => earlyBands(REF + `${nm}v${L + 1}.wav`, psAll));
    const SH0 = windowedShape(1024), T_EARLY = Float64Array.from([512 / 48000]);
    const res = [];
    let kept = 0;
    for (const p of parts) {
      const q = prev.get(p.n); if (!q) continue;
      const dL = p.data.map(d => d.ch[0]), dR = p.data.map(d => d.ch[1]);
      const st = q.stereo;
      // the per-mic two-component fit's cost, the baseline
      const two = [Math.log(st.s1), Math.log(st.s2)];
      const c2 = cost([two[0], two[1], Math.log(st.rL), st.df, st.phL], dL).c + cost([two[0], two[1], Math.log(st.rR), st.df, st.phR], dR).c;
      const SH = process.env.NO_WINDOW ? undefined : windowedShape(frameFor(p.hz / p.n));
      const jAll = psAll.findIndex(q => q.n === p.n);
      const bound = (y, c, cs) => { if (!early || jAll < 0) return 0; const g0 = SH0(toShape(y, c), T_EARLY)[0]; let e = 0, n = 0;
        cs.As.forEach((A, i) => { if (!(A > -1e9)) return; const L = p.layers[i], rec = early[L - 1][c][jAll]; if (!(rec > 0)) return; const ex = 10 * Math.log10(10 ** (A / 10) * g0 + 1e-30) - 10 * Math.log10(rec) - 3; if (ex > 0) e += ex * ex; n++; });
        return n ? e / n : 0; };
      const f = y => { if (!valid(y)) return 1e9; const cL = cost(toShape(y, 0), dL, null, SH), cR = cost(toShape(y, 1), dR, null, SH); return cL.c + cR.c + bound(y, 0, cL) + bound(y, 1, cR); };
      // starts: shares from the two-component fit's amplitudes, a third
      // component faster (prompt) holding 1-10 % of the energy
      const sh2 = r => Math.log(r * r * st.s2 / st.s1); // share of comp 2 against comp 1
      const starts = [];
      for (const sf of [3, 8]) for (const w3 of [0.01, 0.1]) for (const d3 of [0.3, 2]) starts.push([two[0], two[1], Math.log(st.s1 * sf), st.df, d3, sh2(st.rL), Math.log(w3), st.phL, 0, sh2(st.rR), Math.log(w3), st.phR, 0]);
      if (q.three) { const t = q.three; const sh = (r, s) => Math.log(r * r * s / t.s[0]); starts.push([Math.log(t.s[0]), Math.log(t.s[1]), Math.log(t.s[2]), t.d[0], t.d[1], sh(t.r[0], t.s[1]), sh(t.r[1], t.s[2]), t.ph[0], t.ph[1], sh(t.r[0], t.s[1]), sh(t.r[1], t.s[2]), t.ph[0], t.ph[1]]); }
      let best = null;
      for (const s0 of starts) { if (!valid(s0)) continue; const r = nelder(f, s0, [0.3, 0.3, 0.5, 0.1, 0.5, 0.5, 0.7, 0.8, 1, 0.5, 0.7, 0.8, 1], 150); if (!best || r.f < best.f) best = r; }
      if (!best) continue;
      best = nelder(f, best.x, [0.1, 0.1, 0.2, 0.05, 0.2, 0.2, 0.3, 0.4, 0.5, 0.2, 0.3, 0.4, 0.5], 300);
      const nfr = p.data.reduce((a, d) => a + d.t.length, 0) * 2;
      // cost is the mean squared dB error per channel (cost() divides by frames); both channels summed
      const sse2 = (c2 / 2) * nfr, sse3 = (best.f / 2) * nfr;
      const bic2 = nfr * Math.log(sse2 / nfr) + 7 * Math.log(nfr), bic3 = nfr * Math.log(sse3 / nfr) + 13 * Math.log(nfr);
      const keep = bic3 < bic2;
      if (keep) kept++;
      const y = best.x;
      // each channel's starting level at the reference layer (9), dB, from
      // the same fit: the level of component 1's field (the model's other
      // components ride on it by their shares)
      const i9 = p.layers.indexOf(9), A9 = i9 < 0 ? null : [cost(toShape(y, 0), dL, null, SH).As[i9], cost(toShape(y, 1), dR, null, SH).As[i9]].map(a => +a.toFixed(3));
      res.push({ A9, n: p.n, hz: +p.hz.toFixed(2), keep, dBIC: +(bic2 - bic3).toFixed(1), cost2: +(c2 / 2).toFixed(3), cost3: +(best.f / 2).toFixed(3),
        s: y.slice(0, 3).map(v => +Math.exp(v).toFixed(4)), d: [+y[3].toFixed(4), +y[4].toFixed(4)],
        L: { share: shares(y, 0).map(v => +v.toFixed(4)), ph: [+y[7].toFixed(3), +y[8].toFixed(3)] },
        R: { share: shares(y, 1).map(v => +v.toFixed(4)), ph: [+y[11].toFixed(3), +y[12].toFixed(3)] } });
    }
    out[k] = { partials: res };
    fs.writeFileSync(OUTF, JSON.stringify(out));
    console.log(`key ${k}: ${res.length} partials, three kept on ${kept}, ${((Date.now() - t0) / 1000).toFixed(0)} s; mean rms dB two/three ${Math.sqrt(res.reduce((a, q) => a + q.cost2, 0) / res.length).toFixed(2)}/${Math.sqrt(res.reduce((a, q) => a + q.cost3, 0) / res.length).toFixed(2)}`);
  }
}
