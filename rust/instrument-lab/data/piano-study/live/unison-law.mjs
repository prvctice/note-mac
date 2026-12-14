// LIVE.md pass 11, second part: the unison as a law. Today a law key borrows a
// measured unison (its detunes in cents, gains, phases) from a nearby recorded
// key and times it by its own strongest mode (fit.rs, the M2 bake), so two
// neighbouring keys can carry two different recorded keys' beats and their
// middle and late windows jump. Here no key inherits another key's beat:
//
// 1. The mistuning, a law with a wander. Per recorded (fitted) key, its
//    unison's mistuning in cents: the median over partials 1-12 of the
//    two-motion fit's beat |df| / f (decay-fit.json, per-mic model). A
//    robust local fit of ln cents in key (+-HALF keys) is the law; the
//    recorded keys' scatter about it (sd of ln) is the key-to-key wander,
//    and their spread across one key's partials (median within-key sd of
//    ln) the partial-to-partial one. Each key and partial draws its own
//    wander from a fixed hash (the same every bake): a tuner's unisons,
//    not a copy of any recorded key's.
// 2. The aftersound's share follows from it (Weinreich): the slow motion's
//    amplitude against the prompt's, r, grows with the mistuning against
//    the prompt's extra damping, x = 2 pi df / (s1 - s2). Measured on the
//    fitted keys' partials 1-12 (222; correlation of ln r with ln x 0.38):
//    r is flat near 0.115 to x = e^0.5 and grows about as x^0.7 beyond
//    (median 0.29 at x = e^1.5, 0.63 at e^3). ln r = ln 0.115 + 0.7
//    max(0, ln x - 0.5), r at most 1.
// 3. The envelope stays the law's: each partial's beat-free trajectory (its
//    modes' powers summed over the guard windows and two later ones, 3-5
//    and 5-8 s) as the input tables give it, averaged over its neighbours
//    (Gaussian in key, width SIG keys, same partial number, never across
//    A2 or key 90) so no one donor's timing is kept; then s1 >= s2 fitted
//    to that trajectory with r from 2 (r and s1 - s2 solved together).
// 4. Two modes per partial: [0, T60(s1), 1, ph] and [df, T60(s2), r, ph]
//    (phase 0 between them: law-floor.mjs found it the best guess), one pan
//    for both (the partial's first); the partial's level set so its
//    first-window energy (coherent, even-law.mjs E0) is what it was.
// Keys 21-107 (C8 excluded). Held-out keys are never read (only fitted
// keys' fits enter 1 and 2).
// usage: node unison-law.mjs <tables in (A, even-law.mjs)> <tables out>   [env HALF=12 SIG=2 SEED=1]
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const [inF, outF] = process.argv.slice(2);
const T = JSON.parse(fs.readFileSync(inF, 'utf8'));
const F = JSON.parse(fs.readFileSync(here + 'decay-fit.json'));
const HALF = +(process.env.HALF ?? 12), SIG = +(process.env.SIG ?? 2), SEED = +(process.env.SEED ?? 1);
const BREAKS = [45, 90], seg = k => BREAKS.filter(b => k >= b).length;
const db = x => 10 * Math.log10(x + 1e-30), r6 = x => Number(x.toFixed(6));
const CENT = 1200 / Math.LN2;
// 1. the mistuning law and its wander
const fitted = Object.keys(F).map(Number).filter(k => k % 12 !== 3 && k < 108).sort((a, b) => a - b);
const med = a => { const s = [...a].sort((x, y) => x - y); return s[s.length >> 1]; };
const keyCents = {}, within = [];
for (const k of fitted) { const c = F[k].partials.filter(p => p.n <= 12).map(p => Math.log(Math.max(Math.abs(p.stereo.df), 0.005) / p.hz * CENT)); keyCents[k] = med(c);
  const m = c.reduce((a, b) => a + b, 0) / c.length; within.push(Math.sqrt(c.reduce((a, b) => a + (b - m) ** 2, 0) / c.length)); }
function localFit(pts, half) { if (pts.length < 2) return pts[0]?.[1] ?? NaN; let w = pts.map(([x]) => (1 - (Math.abs(x) / (half + 1)) ** 3) ** 3), a = 0;
  for (let it = 0; it < 4; it++) { let sw = 0, sx = 0, sy = 0, sxx = 0, sxy = 0; pts.forEach(([x, y], i) => { sw += w[i]; sx += w[i] * x; sy += w[i] * y; sxx += w[i] * x * x; sxy += w[i] * x * y; });
    const den = sw * sxx - sx * sx, b = Math.abs(den) > 1e-9 ? (sw * sxy - sx * sy) / den : 0; a = (sy - b * sx) / sw;
    const res = pts.map(([x, y]) => y - a - b * x), mad = [...res.map(Math.abs)].sort((p, q) => p - q)[res.length >> 1] * 1.48 + 0.05;
    w = pts.map(([x], i) => (1 - (Math.abs(x) / (half + 1)) ** 3) ** 3 * (Math.abs(res[i]) < 1.5 * mad ? 1 : 1.5 * mad / Math.abs(res[i]))); }
  return a; }
const lawCents = k => localFit(fitted.filter(m => Math.abs(m - k) <= HALF).map(m => [m - k, keyCents[m]]), HALF);
const resid = fitted.map(k => keyCents[k] - localFit(fitted.filter(m => m !== k && Math.abs(m - k) <= HALF).map(m => [m - k, keyCents[m]]), HALF));
// WANDER=<factor> scales both wanders (a diagnosis; 1 = the recorded keys')
const WF = +(process.env.WANDER ?? 1), SD_KEY = WF * Math.sqrt(resid.reduce((a, b) => a + b * b, 0) / resid.length), SD_PART = +(process.env.WANDER_PART ?? WF) * med(within);
// a fixed hash -> standard normal
const hash = (a, b) => { let h = (a * 73856093) ^ (b * 19349663) ^ (SEED * 83492791); h = Math.imul(h ^ (h >>> 13), 1274126177); h ^= h >>> 16; return (h >>> 0) / 4294967296; };
const gauss = (a, b) => { const u = Math.max(hash(a, b), 1e-9), v = hash(a + 1000, b + 7); return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v); };
// 2. the share from the mistuning
// SHARE=fit (a diagnosis): r fitted to the envelope, not from the mistuning
const shareOf = (df, s1, s2, rFree) => { if (process.env.SHARE === 'fit') return rFree; const x = 2 * Math.PI * Math.abs(df) / Math.max(s1 - s2, 1e-3); return Math.min(1, 0.115 * Math.exp(0.7 * Math.max(0, Math.log(x) - 0.5))); };
// 3. the envelope
const XWIN = [[0.03, 0.1], [0.1, 0.2], [0.2, 0.3], [0.3, 0.4], [0.4, 0.8], [0.8, 1.5], [1.5, 3], [3, 5], [5, 8]];
const wm = (s, a, z) => (s < 1e-9 ? 1 : (Math.exp(-2 * s * a) - Math.exp(-2 * s * z)) / (2 * s * (z - a)));
const trajOf = modes => { const w = XWIN.map(([a, z]) => modes.reduce((e, m) => e + m[2] * m[2] * wm(6.908 / m[1], a, z), 0)); return w.map(x => db(x) - db(w[0])); };
const byKey = Object.fromEntries(T.keys.map(k => [k.midi, k]));
function fitWithShare(D, df) { let best = null;
  const tryP = (l1, l2, lr = 0) => { if (l2 > l1) return; const s1 = Math.exp(l1), s2 = Math.exp(l2), r = shareOf(df, s1, s2, Math.exp(lr)); const w = XWIN.map(([a, z]) => wm(s1, a, z) + r * r * wm(s2, a, z)); let e = 0;
    for (let i = 1; i < XWIN.length; i++) { const d = db(w[i]) - db(w[0]) - D[i]; e += d * d * (i >= 7 ? 0.5 : 1); }
    // a prompt faster than the first window is unseen by the trajectory: of two equal fits, the nearer pair of rates
    e += 0.02 * (l1 - l2) ** 2; if (!best || e < best.e) best = { e, s1, s2, r }; };
  const LR = process.env.SHARE === 'fit' ? [-6, -5, -4, -3, -2.5, -2, -1.5, -1, -0.5, 0] : [0];
  for (let l1 = Math.log(0.03); l1 <= Math.log(150); l1 += (LR.length > 1 ? 0.2 : 0.1)) for (let l2 = Math.log(0.01); l2 <= l1 + 1e-9; l2 += (LR.length > 1 ? 0.2 : 0.1)) for (const lr of LR) tryP(l1, l2, lr);
  for (let st = 0.1; st > 0.005; st /= 2) { const b = best; for (const a of [-st, 0, st]) for (const c of [-st, 0, st]) for (const d of (LR.length > 1 ? [-2 * st, 0, 2 * st] : [0])) tryP(Math.log(b.s1) + a, Math.log(b.s2) + c, Math.log(b.r) + d); }
  return best; }
const E0 = p => { let e = 0, n = 0; for (let t = 0.03; t < 0.1; t += 0.0025) { let re = 0, im = 0; for (const m of p.slice(3)) { const a = m[2] * Math.exp(-6.908 * t / m[1]), w = 2 * Math.PI * m[0] * t + m[3]; re += a * Math.cos(w); im += a * Math.sin(w); } e += re * re + im * im; n++; } return p[1] + 10 * Math.log10(e / n + 1e-30); };
const TR = Object.fromEntries(T.keys.map(k => [k.midi, k.partials.map(p => trajOf(p.slice(3)))]));
let rms = 0, cnt = 0; const report = [];
for (const k of T.keys) { if (k.midi >= 108) continue;
  const cents = Math.exp(lawCents(k.midi) + SD_KEY * gauss(k.midi, 0));
  report.push(`${k.midi}:${cents.toFixed(2)}`);
  const pans = [];
  k.partials = k.partials.map((p, j) => {
    let sw = 0; const D = XWIN.map(() => 0);
    for (let m = k.midi - 6; m <= k.midi + 6; m++) { const t = TR[m]?.[j]; if (!t || seg(m) !== seg(k.midi) || m >= 108) continue; const w = Math.exp(-0.5 * ((m - k.midi) / SIG) ** 2); sw += w; t.forEach((x, i) => { D[i] += w * x; }); }
    for (let i = 0; i < D.length; i++) D[i] /= sw;
    const df = p[0] * cents / CENT * Math.exp(SD_PART * gauss(k.midi, j + 1)) * (hash(k.midi, j + 500) < 0.5 ? -1 : 1);
    const f = fitWithShare(D, df); rms += f.e; cnt++;
    const g = 1 / Math.sqrt(1 + f.r * f.r), ph = p.slice(3).reduce((b, m) => (m[2] > b[2] ? m : b))[3]; // the strongest mode's phase: the strike's first milliseconds sum it with the body and the knock
    // TRI=1: from A2 up (three strings) the slow motion is two modes, the
    // unison's two antisymmetric motions, at df and -RHO df with half its
    // power each (a third string's beat against the pair)
    const T2 = r6(Math.min(200, 6.908 / f.s2)), tri = process.env.TRI && k.midi >= 45, RHO = +(process.env.RHO ?? 0.6);
    const q = tri ? [p[0], p[1], p[2], [0, r6(Math.min(200, 6.908 / f.s1)), r6(g), ph], [r6(df), T2, r6(f.r * g / Math.SQRT2), ph], [r6(-RHO * df), T2, r6(f.r * g / Math.SQRT2), ph]]
      : [p[0], p[1], p[2], [0, r6(Math.min(200, 6.908 / f.s1)), r6(g), ph], [r6(df), T2, r6(f.r * g), ph]];
    q[1] = r6(p[1] + E0(p) - E0(q));
    const pp = k.image.partials[j]; pans.push(pp ? [pp[0]] : pp);
    return q; });
  k.image.partials = pans;
}
fs.writeFileSync(outF, JSON.stringify(T));
console.log(`mistuning law: wander sd ${SD_KEY.toFixed(2)} (ln, key to key), ${SD_PART.toFixed(2)} (partial to partial); envelope fit rms ${Math.sqrt(rms / cnt / 8).toFixed(2)} dB\ncents: ${report.join(' ')}`);
