// LIVE.md pass 10: the seam. A law for every key's partials, carried as
// what is heard: per partial frequency, its level (band energy 0.03-0.1 s
// after the strike, dB) and its energy trajectory (each guard window,
// decay-guard.mjs WIN, against the first). Measured on the fitted keys'
// recordings at layer 9 (ref16), at the tables' partial frequencies.
//
//   A (default): a smooth law through the fitted keys for ALL 88 keys,
//     fitted keys included: at key k and frequency f, a robust local linear
//     fit in key over the fitted keys within +-9 semitones (HALF) (tricube
//     weights, Huber), each read at f (log-frequency interpolation over its
//     partials), never across a break (BREAKS: where the strings change: the
//     bichords to trichords and the last damper; the wound/plain change is
//     not known for this piano and is left to the local fit).
//   B (--exact): the fitted keys keep their own (the shipped refit modes);
//     every other key's targets interpolated linearly in key between its two
//     fitted neighbours (option 1).
//
// Each changed partial's modes are refitted to its target trajectory: two
// components on the partial's first two modes' detunes (the beat kept), the
// rest silent (their pans kept), powers summed incoherently over a window
// (the beat averaged), rates and the share by least squares in dB over the
// windows with data; its level so its first-window energy is the target,
// calibrated by the engine's own render of the current tables
// (--renders <dir of s-<k>.wav>, piano_live note at layer 9): the level
// moves by the target minus the render's energy, less the new modes'
// first-window factor against the old's.
// Writes the residuals of the fitted keys from law A (level, tilt, each
// window) to trajectory-residuals.json (--residuals).
// usage: node trajectory-law.mjs <tables.json to edit> --renders <dir> [--exact] [--residuals]
import fs from 'node:fs';
import { takeBands } from './decay-fit.mjs';
import { WIN } from './decay-guard.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const REF = here + '../../../../../artifacts/piano-live/ref16/';
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const file = process.argv[2], EXACT = process.argv.includes('--exact');
const RD = process.argv[process.argv.indexOf('--renders') + 1];
let text = fs.readFileSync(file, 'utf8'); const T = JSON.parse(text);
const db = x => 10 * Math.log10(x + 1e-30);
const HALF = +(process.env.HALF ?? 9); // the local fit reaches this many semitones each side
const BREAKS = [45, 90]; // trichords from A2 (unisonOf); no damper from key 90
const seg = k => BREAKS.filter(b => k >= b).length;
const NW = WIN.length;
const winP = modes => WIN.map(([a, z]) => modes.reduce((e, [g2, s]) => e + g2 * (s < 1e-6 ? 1 : (Math.exp(-2 * s * a) - Math.exp(-2 * s * z)) / (2 * s * (z - a))), 0));
// measured per partial: [hz, L0 (dB), D_1..D_6 (dB re window 0; NaN under floor + 10)]
function measure(path, k) {
  const key = T.keys.find(x => x.midi === k), ps = key.partials.map((p, j) => ({ n: j + 1, hz: p[0] })).filter(p => p.hz < 16000);
  const b = takeBands(path, ps);
  return ps.map((p, j) => { const e = WIN.map(([a, z]) => { let s = 0, n = 0; b.t.forEach((t, i) => { if (t >= a && t < z) { s += b.E[j][i]; n++; } }); return n ? s / n : NaN; });
    const fl = db(b.floor[j]); return { hz: p.hz, L0: db(e[0]), D: e.map(x => (x > 0 && db(x) > fl + 10 && e[0] > 0 ? db(x) - db(e[0]) : NaN)) }; });
}
const fitted = T.keys.filter(k => k.role === 'fitted').map(k => k.midi).filter(k => fs.existsSync(REF + `${nm(k)}v9.wav`));
const M = Object.fromEntries(fitted.map(k => [k, measure(REF + `${nm(k)}v9.wav`, k)]));
// ENVELOPE (default; RAW=1 for the measured band trajectory): a recording's
// band trajectory carries its unison's beat, whose dips at one key and
// peaks at the next are not decay and do not interpolate. The trajectory a
// law carries is the decay estimator's envelope instead (decay-fit.json:
// the two components' powers summed, the beat taken out), in the same
// windows; the level stays the measured first-window energy.
const F2 = JSON.parse(fs.readFileSync(here + 'decay-fit.json'));
if (!process.env.RAW) for (const k of fitted) { const qs = F2[k]?.partials ?? [];
  M[k].forEach(r => { const q = qs.find(x => Math.abs(x.hz - r.hz) < 5); if (!q) { r.D = r.D.map(() => NaN); return; }
    const P = winP([[1, q.s1], [q.r * q.r, q.s2]]); r.D = P.map((x, w) => (isFinite(r.D[w]) || w <= 3 ? db(x) - db(P[0]) : NaN)); }); }
// a key's measured value of field (L0 or D[w]) at frequency hz (log interp), NaN outside its data
function readAt(rows, hz, get) {
  const pts = rows.map(r => [Math.log(r.hz), get(r)]).filter(p => isFinite(p[1])); if (!pts.length) return NaN;
  const lf = Math.log(hz); if (lf < pts[0][0] - 0.05 || lf > pts[pts.length - 1][0] + 0.05) return NaN;
  if (lf <= pts[0][0]) return pts[0][1]; if (lf >= pts[pts.length - 1][0]) return pts[pts.length - 1][1];
  for (let i = 1; i < pts.length; i++) if (lf <= pts[i][0]) { const u = (lf - pts[i - 1][0]) / (pts[i][0] - pts[i - 1][0]); return pts[i - 1][1] + u * (pts[i][1] - pts[i - 1][1]); }
}
// law A: robust local linear fit in key
function lawA(k, hz, get) {
  const pts = fitted.filter(m => Math.abs(m - k) <= HALF && seg(m) === seg(k)).map(m => [m - k, readAt(M[m], hz, get)]).filter(p => isFinite(p[1]));
  if (pts.length < 2) return pts.length ? pts[0][1] : NaN;
  let w = pts.map(([x]) => (1 - (Math.abs(x) / (HALF + 1)) ** 3) ** 3), a = 0, b = 0;
  for (let it = 0; it < 4; it++) { let sw = 0, sx = 0, sy = 0, sxx = 0, sxy = 0; pts.forEach(([x, y], i) => { sw += w[i]; sx += w[i] * x; sy += w[i] * y; sxx += w[i] * x * x; sxy += w[i] * x * y; });
    const den = sw * sxx - sx * sx; b = Math.abs(den) > 1e-9 ? (sw * sxy - sx * sy) / den : 0; a = (sy - b * sx) / sw;
    const res = pts.map(([x, y]) => y - a - b * x), mad = [...res.map(Math.abs)].sort((p, q) => p - q)[res.length >> 1] * 1.48 + 0.3;
    w = pts.map(([x], i) => (1 - (Math.abs(x) / (HALF + 1)) ** 3) ** 3 * (Math.abs(res[i]) < 1.5 * mad ? 1 : 1.5 * mad / Math.abs(res[i]))); }
  return a; // at x = 0
}
// option B: linear in key between the two fitted neighbours (exact at fitted keys)
function lawB(k, hz, get) {
  if (M[k]) return readAt(M[k], hz, get);
  const lo = [...fitted].reverse().find(m => m < k), hi = fitted.find(m => m > k);
  const vl = lo !== undefined ? readAt(M[lo], hz, get) : NaN, vh = hi !== undefined ? readAt(M[hi], hz, get) : NaN;
  if (!isFinite(vl)) return vh; if (!isFinite(vh)) return vl; const u = (k - lo) / (hi - lo); return vl + u * (vh - vl);
}
const law = EXACT ? lawB : lawA;
// the engine's render of the current tables, per partial first-window energy
const R = {}; const renderL0 = (k) => (R[k] ??= measure(`${RD}/s-${k}.wav`, k));
// mean power of modes [[g2, s], ...] (incoherent) in each window

function fitTwo(target) { // target D[1..6] (some NaN): returns [s1, s2, share1]
  let best = null;
  for (let a = Math.log(0.05); a <= Math.log(80); a += 0.12) for (let b = Math.log(0.02); b <= a; b += 0.12) for (const w1 of [0.02, 0.05, 0.1, 0.2, 0.35, 0.5, 0.65, 0.8, 0.9, 0.97, 1]) {
    const P = winP([[w1, Math.exp(a)], [1 - w1, Math.exp(b)]]); let e = 0, n = 0;
    for (let i = 1; i < NW; i++) if (isFinite(target[i])) { const d = db(P[i]) - db(P[0]) - target[i]; e += d * d; n++; }
    if (n && (!best || e / n < best.e)) best = { e: e / n, s1: Math.exp(a), s2: Math.exp(b), w1 }; }
  return best;
}
const r4 = x => Number(x.toFixed(4)); const T60 = s => Math.min(60, 6.908 / s);
// the engine's units against the recordings': the median over the fitted
// keys' partials (within 30 dB of each key's strongest) of render minus
// recording, first window (the shipped tables match the recordings there)
const CAL = (() => { const d = []; for (const k of fitted) { const rec = M[k], ren = renderL0(k), top = Math.max(...rec.map(r => r.L0)); rec.forEach((r, j) => { if (r.L0 > top - 30 && isFinite(ren[j]?.L0)) d.push(ren[j].L0 - r.L0); }); } d.sort((a, b) => a - b); return d[d.length >> 1]; })();
console.log('engine minus recording, first window, median dB', CAL.toFixed(2));
let edited = 0; const resid = {};
for (const k of T.keys) {
  if (EXACT && M[k.midi]) continue; // option B: fitted keys exact (their shipped modes)
  const head = `"midi":${k.midi},"role":"${k.role}"`, at0 = text.indexOf(head), p0 = text.indexOf('"partials":', at0), p1 = text.indexOf(',"body":', p0);
  let segText = text.slice(p0, p1), j = 0; const ren = renderL0(k.midi);
  segText = segText.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),((?:\[[^\[\]]*\],?)+)\]/g, (m0, hz, lv, vel, modes) => {
    const jj = j++; const f = +hz; if (f >= 16000) return m0;
    const L0 = law(k.midi, f, r => r.L0), D = WIN.map((_, w) => (w === 0 ? 0 : law(k.midi, f, r => r.D[w])));
    if (!isFinite(L0) || D.slice(1).filter(isFinite).length < (+(process.env.MINW ?? 6))) return m0; // every window measured (MINW), else the shipped modes
    const old = JSON.parse(`[${modes}]`), fit = fitTwo(D); if (!fit || fit.e > 9) return m0;
    const oldModes = old.map(m => [m[2] * m[2], 6.908 / m[1]]), g = [Math.sqrt(fit.w1), Math.sqrt(1 - fit.w1)];
    const newModes = [[fit.w1, fit.s1], [1 - fit.w1, fit.s2]];
    const rL0 = ren[jj]?.L0; if (!isFinite(rL0)) return m0;
    const lvNew = +lv + (L0 + CAL - rL0) - (db(winP(newModes)[0]) - db(winP(oldModes)[0]));
    edited++;
    const det2 = old[1] ? old[1][0] : 0.3, ph = old[0][3];
    const extra = old.slice(2).map(m => `,[${m[0]},${m[1]},0,${m[3]}]`).join('');
    return `[${hz},${r4(lvNew)},${vel},[${old[0][0]},${r4(T60(fit.s1))},${r4(g[0])},${ph}],[${det2},${r4(T60(fit.s2))},${r4(g[1])},${old[1] ? old[1][3] : ph}]${extra}]`;
  });
  text = text.slice(0, p0) + segText + text.slice(p1);
}
fs.writeFileSync(file, text);
console.log(`${EXACT ? 'B (fitted exact, interpolated between)' : 'A (smooth law, all keys)'}: edited ${edited} partials`);
if (process.argv.includes('--residuals')) {
  // the fitted keys' own measurement minus law A, per key: level (energy-weighted over partials), tilt (dB per octave of the level residual), each window (weighted)
  for (const k of fitted) { const rows = M[k]; let sw = 0; const acc = { level: 0, w: Array(NW).fill(0), ww: Array(NW).fill(0) }; const tl = [];
    rows.forEach(r => { const wgt = 10 ** (r.L0 / 10), dl = r.L0 - lawA(k, r.hz, x => x.L0); if (!isFinite(dl)) return; sw += wgt; acc.level += wgt * dl; tl.push([Math.log2(r.hz), dl, wgt]);
      for (let w = 1; w < NW; w++) { const d = r.D[w] - lawA(k, r.hz, x => x.D[w]); if (isFinite(d)) { acc.w[w] += wgt * d; acc.ww[w] += wgt; } } });
    let sx = 0, sy = 0, sxx = 0, sxy = 0, sn = 0; tl.forEach(([x, y, q]) => { const w = Math.sqrt(q); sn += w; sx += w * x; sy += w * y; sxx += w * x * x; sxy += w * x * y; });
    resid[nm(k)] = { level: +(acc.level / sw).toFixed(2), tilt: +((sn * sxy - sx * sy) / (sn * sxx - sx * sx)).toFixed(2), early: +(([1, 2, 3].reduce((a, w) => a + acc.w[w], 0) / [1, 2, 3].reduce((a, w) => a + acc.ww[w], 0)) || 0).toFixed(2), middle: +(([4, 5].reduce((a, w) => a + acc.w[w], 0) / [4, 5].reduce((a, w) => a + acc.ww[w], 0)) || 0).toFixed(2), late: +((acc.w[6] / acc.ww[6]) || 0).toFixed(2) }; }
  fs.writeFileSync(here + 'trajectory-residuals.json', JSON.stringify(resid, null, 1));
  console.log(Object.entries(resid).map(([n, r]) => `${n} ${r.level}/${r.tilt}/${r.early}/${r.middle}/${r.late}`).join(' | '));
}
