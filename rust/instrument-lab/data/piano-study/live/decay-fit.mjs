// LIVE.md pass 10, A: one decay estimator for the whole keyboard.
//
// Per partial of a sampled key, the power in its band (bins within +-W of
// the recording's partial frequency, W = min(15 Hz, 0.45 spacing); Hann
// 4096-sample frames, hop 1024, both channels) is read from 50 ms after the
// strike (the knock gated out) to 2.5 s before the file's end (the
// reference's 2 s fade), at all 16 layers. The model is two modes of the
// string, the unison's two motions, each its own damped sinusoid:
//   P_L(t) = A_L [ e^{-2 s1 t} + r^2 e^{-2 s2 t} + 2 r e^{-(s1+s2) t} cos(2 pi df t + phi) ] + N_L
// so the prompt sound (s1), the aftersound (s2) and their beating (df, phi)
// are one model: beating is not read as decay, and a slow stage cannot hide
// under a fast one. s1, s2, r, df, phi are the string's and shared by the
// 16 takes (a string's decay does not depend on how hard it was struck);
// each take has its own starting power A_L and its own floor N_L (the same
// band's power midway between partials over the take's last 2 s). The fit
// is in dB, frames weighted equally, every frame down into the floor kept
// (the floor term explains them).
//
// Pass 1 fits every partial on its own (multi-start Nelder-Mead over
// ln s1, ln s2, ln r, df, phi; A_L profiled). Pass 2 adds a hierarchical
// prior from the key's own partials: ln s1 and ln s2 near their key's
// robust line in ln frequency, with a width set by how much the partial
// can say (narrow when it is readable in few takes or for less than
// 0.5 s, wide when it is readable long in many).
// Per take, its residual rms against the joint fit: a take whose residual is
// over twice the partial's median take, on more than a third of the key's
// partials, is listed (a bad take or a nonlinearity).
// usage: node decay-fit.mjs [keys, e.g. 57,72]  -> decay-fit.json (merged)
import fs from 'node:fs';
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
import { partialsOf } from './harm.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const R = here + '../../../../../artifacts/piano-live/ref16/';
const OUTF = here + 'decay-fit.json';
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
// frames: as short as the partial spacing allows (a bin under an eighth of
// the spacing): 4096 samples (85 ms) through the middle, 2048 from about
// C5, 1024 from about C6, so the top's fast first stage (pass 2: A6 falls
// 15-19 dB in its first 100 ms) is not averaged away; hop a quarter frame;
// the knock gated out from 30 ms.
const T0 = 0.03;
const frameFor = sp => (sp >= 900 ? 1024 : sp >= 450 ? 2048 : 4096);
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]];[im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const ur = re[i + k], ui = im[i + k], vr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, vi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + l / 2] = ur - vr; im[i + k + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
// per take: band powers for every partial over time, and the floor per partial
export function takeBands(path, ps) {
  const sp = ps.length > 1 ? ps[1].hz - ps[0].hz : 1e9, NFFT = frameFor(sp), HOP = NFFT / 4;
  const HANN = Float64Array.from({ length: NFFT }, (_, i) => 0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / NFFT));
  const w = readWav(path), rate = w.rate, on = strike(w) + Math.round(T0 * rate), end = w.ch[0].length - Math.round(2.5 * rate);
  const df = rate / NFFT, W = Math.max(15, Math.min(2 * df, 0.45 * sp));
  const ranges = ps.map(p => [Math.max(1, Math.floor((p.hz - W) / df)), Math.ceil((p.hz + W) / df)]);
  const between = ps.map(p => [Math.max(1, Math.floor((p.hz + 0.5 * sp - W) / df)), Math.ceil((p.hz + 0.5 * sp + W) / df)]);
  const frames = Math.max(0, Math.floor((end - on - NFFT) / HOP));
  const t = [], E = ps.map(() => []), B = ps.map(() => []), EC = [ps.map(() => []), ps.map(() => [])], BC = [ps.map(() => []), ps.map(() => [])];
  const PC = [new Float64Array(NFFT / 2), new Float64Array(NFFT / 2)];
  const re = new Float64Array(NFFT), im = new Float64Array(NFFT), P = new Float64Array(NFFT / 2);
  for (let f = 0; f < frames; f++) {
    P.fill(0);
    w.ch.slice(0, 2).forEach((c, ci) => { for (let i = 0; i < NFFT; i++) { re[i] = c[on + f * HOP + i] * HANN[i]; im[i] = 0; } fft(re, im); for (let k = 0; k < NFFT / 2; k++) { const v = re[k] * re[k] + im[k] * im[k]; P[k] += v; PC[ci][k] = v; } });
    t.push(T0 + (f * HOP + NFFT / 2) / rate);
    ps.forEach((p, j) => { let e = 0; for (let k = ranges[j][0]; k <= ranges[j][1] && k < P.length; k++) e += P[k]; E[j].push(e); let b = 0; for (let k = between[j][0]; k <= between[j][1] && k < P.length; k++) b += P[k]; B[j].push(b);
      for (let ci = 0; ci < 2; ci++) { let ec = 0, bc = 0; for (let k = ranges[j][0]; k <= ranges[j][1] && k < P.length; k++) ec += PC[ci][k]; for (let k = between[j][0]; k <= between[j][1] && k < P.length; k++) bc += PC[ci][k]; EC[ci][j].push(ec); BC[ci][j].push(bc); } });
  }
  // floor: the between bins over the last 2 s of the read span
  const nLast = Math.min(t.length, Math.round(2 / (HOP / rate)));
  const floor = B.map(b => { const s = b.slice(b.length - nLast).sort((x, y) => x - y); return s.length ? s[s.length >> 1] : 1e-30; });
  const floorC = BC.map(bb => bb.map(b => { const q = b.slice(b.length - nLast).sort((x, y) => x - y); return q.length ? q[q.length >> 1] : 1e-30; }));
  return { t: Float64Array.from(t), E, floor, EC, floorC };
}
const db = x => 10 * Math.log10(x + 1e-30);
// three components (pass 10: a fast prompt under a beating pair, as at A6):
// x = [ln s1, ln s2, ln s3, ln r2, ln r3, d2, d3, phi2, phi3] (component 1 has
// amplitude 1, frequency offset 0)
function shape3(x, t) { const [l1, l2, l3, lr2, lr3, d2, d3, p2, p3] = x, s1 = Math.exp(l1), s2 = Math.exp(l2), s3 = Math.exp(l3), r2 = Math.exp(lr2), r3 = Math.exp(lr3);
  const g = new Float64Array(t.length); for (let i = 0; i < t.length; i++) { const a = Math.exp(-s1 * t[i]), b = r2 * Math.exp(-s2 * t[i]), c = r3 * Math.exp(-s3 * t[i]), w2 = 2 * Math.PI * d2 * t[i] + p2, w3 = 2 * Math.PI * d3 * t[i] + p3;
    const re = a + b * Math.cos(w2) + c * Math.cos(w3), im = b * Math.sin(w2) + c * Math.sin(w3); g[i] = re * re + im * im; } return g; }
function shape(x, t) { if (x.length === 9) return shape3(x, t); const [ls1, ls2, lr, dfq, ph] = x, s1 = Math.exp(ls1), s2 = Math.exp(ls2), r = Math.exp(lr);
  const g = new Float64Array(t.length); for (let i = 0; i < t.length; i++) { const a = Math.exp(-2 * s1 * t[i]), b = Math.exp(-2 * s2 * t[i]); g[i] = a + r * r * b + 2 * r * Math.sqrt(a * b) * Math.cos(2 * Math.PI * dfq * t[i] + ph); } return g; }
// cost over the takes; A_L by 1-D log-domain search around the median ratio
export function cost(x, data, prior, shapeFn = shape) {
  let c = 0, n = 0; const As = [], rms = [];
  for (const d of data) {
    const g = shapeFn(x, d.t); const N = d.floor;
    // initial A from frames over the floor by 10 dB
    // A_L: the mean log ratio over the frames 10 dB over the floor (the
    // power-weighted fit's start; refined by two Gauss-Newton steps)
    let A = 0, m = 0; for (let i = 0; i < g.length; i++) if (d.y[i] > d.fdb + 10 && g[i] > 1e-6) { A += d.y[i] - db(g[i]); m++; }
    if (!m) { As.push(NaN); rms.push(NaN); continue; }
    A /= m;
    for (let it = 0; it < 2; it++) { let num = 0, den = 0; for (let i = 0; i < g.length; i++) { const s = 10 ** (A / 10) * Math.max(g[i], 1e-12), mdl = db(s + N), dd = s / (s + N); num += dd * (d.y[i] - mdl); den += dd * dd; } if (den > 0) A += num / den; }
    let e = 0; for (let i = 0; i < g.length; i++) { const r = db(10 ** (A / 10) * Math.max(g[i], 1e-12) + N) - d.y[i]; e += r * r; }
    c += e; n += g.length; As.push(A); rms.push(Math.sqrt(e / g.length));
  }
  return { c: c / Math.max(n, 1) + (prior ? prior(x) : 0), As, rms };
}
export function nelder(f, x0, step, iters) { const n = x0.length; let S = [x0.slice()]; for (let i = 0; i < n; i++) { const x = x0.slice(); x[i] += step[i]; S.push(x); } let F = S.map(f);
  for (let it = 0; it < iters; it++) { const o = F.map((v, i) => i).sort((a, b) => F[a] - F[b]); S = o.map(i => S[i]); F = o.map(i => F[i]); const c = Array(n).fill(0); for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) c[j] += S[i][j] / n; const at = t => c.map((v, j) => v + t * (S[n][j] - v)); const xr = at(-1), fr = f(xr);
    if (fr < F[0]) { const xe = at(-2), fe = f(xe); if (fe < fr) { S[n] = xe; F[n] = fe; } else { S[n] = xr; F[n] = fr; } } else if (fr < F[n - 1]) { S[n] = xr; F[n] = fr; } else { const xc = at(0.5), fc = f(xc); if (fc < F[n]) { S[n] = xc; F[n] = fc; } else { for (let i = 1; i <= n; i++) { S[i] = S[i].map((v, j) => S[0][j] + 0.5 * (v - S[0][j])); F[i] = f(S[i]); } } } }
  const b = F.indexOf(Math.min(...F)); return { x: S[b], f: F[b] }; }
export function fitPartial(data, prior, start) {
  const valid = x => Math.exp(x[0]) < 200 && Math.exp(x[1]) < 200 && Math.exp(x[0]) > 1e-3 && Math.exp(x[1]) > 1e-3 && Math.abs(x[3]) < 8 && x[2] < 3 && x[2] > -6;
  const f = x => (valid(x) ? cost(x, data, prior).c : 1e9);
  // rough rates from the takes' early and late slopes
  let best = null;
  const starts = start ? [start] : [];
  if (!start) for (const [s1, s2, r0] of [[1.5, 0.3, 0.3], [6, 0.8, 0.3], [20, 3, 0.3], [25, 1, 0.15], [40, 2, 0.1]]) for (const dfq of [0.1, 0.6, 2]) starts.push([Math.log(s1), Math.log(s2), Math.log(r0), dfq, 1]);
  for (const s0 of starts) { const r = nelder(f, s0, [0.5, 0.5, 0.7, 0.2, 1.0], start ? 120 : 70); if (!best || r.f < best.f) best = r; }
  const fin = nelder(f, best.x, [0.2, 0.2, 0.3, 0.05, 0.4], 120);
  let x = fin.x; if (x[1] > x[0]) { // order: s1 the faster (prompt), s2 the slower
    const r = Math.exp(x[2]); x = [x[1], x[0], -x[2], -x[3], -x[4]]; if (!(r > 0)) x[2] = 0; }
  const c = cost(x, data, prior);
  return { x, f: c.c, As: c.As, rms: c.rms };
}
// pass 10: each partial's band power in one short frame from the strike
// (1024-sample Hann, centre 10.7 ms at 48 kHz), per channel: what the
// recording holds in its first milliseconds (knock included), for an upper
// bound on a fitted prompt component's extrapolation to the strike
export function earlyBands(path, ps, nfft = 1024) {
  const w = readWav(path), on = strike(w), sp = ps.length > 1 ? ps[1].hz - ps[0].hz : 1e9, df = w.rate / nfft, W = Math.max(df, Math.min(15, 0.45 * sp));
  const HANN = Float64Array.from({ length: nfft }, (_, i) => 0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / nfft));
  return [0, 1].map(ci => { const c = w.ch[Math.min(ci, w.ch.length - 1)], re = new Float64Array(nfft), im = new Float64Array(nfft); for (let i = 0; i < nfft; i++) { re[i] = (c[on + i] ?? 0) * HANN[i]; im[i] = 0; } fft(re, im);
    return ps.map(p => { let e = 0; for (let k = Math.max(1, Math.floor((p.hz - W) / df)); k <= Math.ceil((p.hz + W) / df) && k < nfft / 2; k++) e += re[k] * re[k] + im[k] * im[k]; return e; }); });
}
// the partials' data for one key
export function keyData(k) {
  const nm = names[k % 12] + (Math.floor(k / 12) - 1), ps = partialsOf(k).filter(p => p.hz < 16000);
  const takes = []; for (let L = 1; L <= 16; L++) takes.push(takeBands(R + `${nm}v${L}.wav`, ps));
  return ps.map((p, j) => {
    // frames: everything over the floor + 3 dB, then 10 floor frames; at most
    // 160 per take, thinned evenly in log time (the early decay keeps its weight)
    const data = takes.map(tk => { const y = tk.E[j].map(db), fdb = db(tk.floor[j]); let last = 0; for (let i = 0; i < y.length; i++) if (y[i] > fdb + 3) last = i; const end = Math.min(y.length, last + 11);
      const keep = []; const tt = tk.t; let prev = -1; for (let q = 0; q < 160; q++) { const tq = tt[0] * Math.pow(tt[Math.max(0, end - 1)] / tt[0], q / 159); let i = prev + 1; while (i < end - 1 && tt[i] < tq) i++; if (i < end && i > prev) { keep.push(i); prev = i; } }
      const ch = [0, 1].map(ci => ({ t: Float64Array.from(keep.map(i => tt[i])), y: keep.map(i => db(tk.EC[ci][j][i])), floor: tk.floorC[ci][j], fdb: db(tk.floorC[ci][j]) }));
      return { t: Float64Array.from(keep.map(i => tt[i])), y: keep.map(i => y[i]), floor: tk.floor[j], fdb, ch }; });
    // readability: takes and duration over the floor by 10 dB
    const read = data.map(d => { let last = -1; for (let i = 0; i < d.y.length; i++) if (d.y[i] > d.fdb + 10) last = i; return last < 0 ? 0 : d.t[last]; });
    return { n: p.n, hz: p.hz, data: data.filter((d, i) => read[i] > 0.3), layers: read.map((r, i) => (r > 0.3 ? i + 1 : 0)).filter(Boolean), readS: read };
  });
}
if (process.argv[1]?.endsWith('decay-fit.mjs')) {
  const keys = process.argv[2] ? process.argv[2].split(',').map(Number) : [...Array(29)].map((_, i) => 21 + 3 * i);
  const out = fs.existsSync(OUTF) ? JSON.parse(fs.readFileSync(OUTF)) : {};
  for (const k of keys) {
    const t0 = Date.now(); const parts = keyData(k).filter(p => p.data.length >= 3);
    // pass 1
    const p1 = parts.map(p => ({ p, r: fitPartial(p.data) }));
    // the key's robust lines of ln s1, ln s2 against ln f
    const line = idx => { const pts = p1.map(({ p, r }) => [Math.log(p.hz), r.x[idx]]); const xs = pts.map(q => q[0]), m = xs.reduce((a, b) => a + b, 0) / xs.length; let sxy = 0, sxx = 0; const ym = pts.reduce((a, q) => a + q[1], 0) / pts.length; pts.forEach(([x, y]) => { sxy += (x - m) * (y - ym); sxx += (x - m) ** 2; }); const b = sxx ? sxy / sxx : 0; return lf => ym + b * (lf - m); };
    const L1 = line(0), L2 = line(1);
    // pass 2 with the prior
    const res = p1.map(({ p, r }) => {
      const span = Math.max(...p.readS), nt = p.data.length;
      const tau = 0.15 + 0.85 * Math.min(1, (nt / 16) * (span / 2)); // ln-rate width: narrow if little data
      const pr = x => ((x[0] - L1(Math.log(p.hz))) / tau) ** 2 * 0.05 + ((x[1] - L2(Math.log(p.hz))) / tau) ** 2 * 0.05;
      const r2 = fitPartial(p.data, pr, r.x);
      const med = [...r2.rms].filter(v => !isNaN(v)).sort((a, b) => a - b), mr = med[med.length >> 1];
      // pass 2b: a third component, kept only if it pays for its four
      // parameters (BIC over every frame of every take: n ln(SSE/n) + k ln n)
      // (only where the unison has three strings: A2 up, unisonOf in hammer-sim.mjs)
      let three = null;
      if (k >= 45) { const nfr = p.data.reduce((a, d) => a + d.t.length, 0), sse2 = r2.f * nfr;
        const x2 = r2.x, starts3 = [];
        for (const sf of [15, 30, 60]) for (const d3 of [0.3, 1.5, 4]) starts3.push([Math.log(sf), x2[0], x2[1], x2[2] + Math.log(1), x2[2], d3, x2[3], 0, x2[4]]);
        const v3 = y => Math.exp(y[0]) < 300 && Math.exp(y[1]) < 300 && Math.exp(y[2]) < 300 && y.slice(0, 3).every(v => Math.exp(v) > 1e-3) && y[3] < 4 && y[4] < 4 && y[3] > -7 && y[4] > -7 && Math.abs(y[5]) < 10 && Math.abs(y[6]) < 10;
        const f3 = y => (v3(y) ? cost(y, p.data).c : 1e9);
        let b3 = null; for (const s0 of starts3) { const rr = nelder(f3, s0, [0.5, 0.3, 0.3, 0.7, 0.7, 0.3, 0.2, 1, 1], 120); if (!b3 || rr.f < b3.f) b3 = rr; }
        b3 = nelder(f3, b3.x, [0.2, 0.15, 0.15, 0.3, 0.3, 0.1, 0.05, 0.5, 0.5], 200);
        const sse3 = b3.f * nfr, bic2 = nfr * Math.log(sse2 / nfr) + 5 * Math.log(nfr), bic3 = nfr * Math.log(sse3 / nfr) + 9 * Math.log(nfr);
        if (bic3 < bic2) { const c3 = cost(b3.x, p.data); three = { x: b3.x, s: b3.x.slice(0, 3).map(Math.exp), r: b3.x.slice(3, 5).map(Math.exp), d: b3.x.slice(5, 7), ph: b3.x.slice(7, 9), cost: b3.f, A: c3.As.map(a => +a.toFixed(2)), dBIC: +(bic2 - bic3).toFixed(1) }; } }
      // pass 3, the two microphones as the engine plays them: the rates and
      // the beat frequency are the string's, shared; each channel its own
      // beat depth r_c and phase phi_c (and its own starting levels and floors)
      const dL = p.data.map(d => d.ch[0]), dR = p.data.map(d => d.ch[1]);
      const x0 = r2.x, st = [x0[0], x0[1], x0[3], x0[2], x0[4], x0[2], x0[4]];
      const cs = y => { if (!(Math.exp(y[0]) < 200 && Math.exp(y[1]) < 200 && Math.abs(y[2]) < 8 && y[3] < 3 && y[5] < 3 && y[3] > -6 && y[5] > -6)) return 1e9; return cost([y[0], y[1], y[3], y[2], y[4]], dL, pr).c + cost([y[0], y[1], y[5], y[2], y[6]], dR, pr).c; };
      const r3 = nelder(cs, st, [0.15, 0.15, 0.05, 0.4, 0.6, 0.4, 0.6], 200);
      const y3 = r3.x;
      return { three, stereo: { s1: Math.exp(y3[0]), s2: Math.exp(y3[1]), df: y3[2], rL: Math.exp(y3[3]), phL: y3[4], rR: Math.exp(y3[5]), phR: y3[6], cost: r3.f / 2 }, n: p.n, hz: +p.hz.toFixed(2), s1: Math.exp(r2.x[0]), s2: Math.exp(r2.x[1]), r: Math.exp(r2.x[2]), df: r2.x[3], phi: r2.x[4], layers: p.layers, A: r2.As.map(a => +a.toFixed(2)), rms: r2.rms.map(v => +v.toFixed(2)), rmsMed: mr, cost: r2.f, tau, span };
    });
    // takes that disagree
    const badTake = {}; for (const q of res) q.rms.forEach((v, i) => { if (v > 2 * q.rmsMed) badTake[q.layers[i]] = (badTake[q.layers[i]] ?? 0) + 1; });
    const flagged = Object.entries(badTake).filter(([, c]) => c > res.length / 3).map(([L, c]) => `${L} (${c}/${res.length})`);
    out[k] = { partials: res, flaggedTakes: flagged };
    fs.writeFileSync(OUTF, JSON.stringify(out));
    console.log(`key ${k}: ${res.length} partials, ${((Date.now() - t0) / 1000).toFixed(0)} s; takes off the joint fit: ${flagged.join(', ') || 'none'}; ` + res.slice(0, 12).map(q => `${q.n}: T60 ${(6.908 / q.s1).toFixed(1)}/${(6.908 / q.s2).toFixed(1)} s r ${q.r.toFixed(2)} beat ${Math.abs(q.df).toFixed(2)} Hz rms ${q.rmsMed.toFixed(1)}`).join(' | '));
  }
}
