// LIVE.md pass 6, step 3: bake the hammer meeting the string into the
// tables. For every key: the hammer's parameters (hammer-law-phys.json: a
// fitted key its own fit, every other key the law), the key's own string
// (its table partials' frequencies and decays, the unison prior, x0's law),
// simulated at the 16 nodes' hammer speeds (the layers' median take speeds,
// smoothed: a quadratic in the layer of ln speed). Each partial's gain at a
// node is its amplitude there re the reference velocity's node (9/16, node
// 8). Each partial's level at the reference velocity moves so that its mean
// over the layers where the nearest recorded key reads it (hammer-data.mjs,
// all 16 layers) is what the previous tables gave there: levels stay where
// the recordings put them; only their change with velocity is new.
// --model=old bakes the smooth contact law refitted on the 16 layers
// (hammer-law-old.json: per key T0, alpha, q; the layers' median impulse)
// into the same grid instead.
// Pass 7: --model=stulov (hammer-law-stulov.json: Stulov's measured hammers
// refitted, slow limit) and --velocity=<velocity-law-*.json>: each key's
// strike at the 16 nodes from the velocity law in key (velocity-law.mjs),
// re the reference layer, instead of one keyboard map; for the hammer
// models the reference speed per key is the law of the takes' layer-9
// speeds (quadratic in key).
// usage: node hammer-bake.mjs <note-grand.json> [--law-only] [--model=phys|old|stulov] [--velocity=file]
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { partialsOf, SAMPLED } from './hammer-data.mjs';
import { unpack, unpackS, TAU0 } from './hammer-fit.mjs';
const here = fileURLToPath(new URL('.', import.meta.url));
const MODEL = (process.argv.find(a => a.startsWith('--model=')) ?? '--model=phys').slice(8);
const L = JSON.parse(fs.readFileSync(here + `hammer-law-${MODEL}.json`));
const lawOnly = process.argv.includes('--law-only');
const file = process.argv[2];
let text = fs.readFileSync(file, 'utf8');
const t = JSON.parse(text);
const vref = t.reference_velocity;
if (Math.abs(vref * 16 - 9) > 1e-9) throw Error('the grid assumes the reference velocity 9/16');
// node speeds (or impulses): a quadratic in the layer through the layers'
// median takes, layers 2-16 (layer 1 reads too few partials to place its takes)
const sp = L.speeds;
const fit2 = (() => { const n = 3, A = Array.from({ length: n }, () => Array(n + 1).fill(0)); sp.forEach((y, i) => { if (i < 1) return; const x = i + 1, b = [1, x, x * x]; for (let r = 0; r < n; r++) { for (let c = 0; c < n; c++) A[r][c] += b[r] * b[c]; A[r][n] += b[r] * y; } }); for (let i = 0; i < n; i++) { for (let r = 0; r < n; r++) if (r !== i) { const f = A[r][i] / A[i][i]; for (let c = i; c <= n; c++) A[r][c] -= f * A[i][c]; } } return A.map((r, i) => r[n] / r[i]); })();
const nodeU = sp.map((_, i) => fit2[0] + fit2[1] * (i + 1) + fit2[2] * (i + 1) ** 2);
for (let i = 1; i < 16; i++) if (!(nodeU[i] > nodeU[i - 1])) throw Error('node speeds not rising');
const nodeSpeed = nodeU.map(Math.exp);
const VEL = process.argv.find(a => a.startsWith('--velocity='));
const V = VEL ? JSON.parse(fs.readFileSync(here + VEL.slice(11))) : null;
const vlaw = (k, L) => { const z = (k - 60) / 40, x = (L - 9) / 16; const b = [x, x * z, x * z * z, x * x, x * x * z, x * x * z * z]; return b.reduce((s, v, j) => s + v * V.coef[j], 0); };
// per key node strikes: impulses (dB) or log speeds
const nodeOf = k => (V ? [...Array(16)].map((_, i) => (MODEL === 'old' ? vlaw(k, i + 1) : L.u9[k] + vlaw(k, i + 1) / V.scale)) : nodeU);
console.error(MODEL === 'phys' ? 'node speeds m/s: ' + nodeSpeed.map(v => v.toFixed(2)).join(' ') : 'node impulses dB: ' + nodeU.map(v => v.toFixed(1)).join(' '));
if (MODEL === 'phys') console.error('octaves of speed per unit velocity (layers 4-16):', (Math.log2(nodeSpeed[15] / nodeSpeed[3]) / (12 / 16)).toFixed(2));
const near = midi => SAMPLED.reduce((a, b) => (Math.abs(b - midi) < Math.abs(a - midi) ? b : a));
const readCache = {};
const readable = (midi, n) => { const k = near(midi); const ps = (readCache[k] ??= partialsOf(k)); const p = ps.find(q => q.n === n); const ok = p ? p.ok : null; return ok && ok.some(Boolean) ? ok : [...Array(16)].map((_, i) => i >= 11); };
const r2 = x => Number(x.toFixed(2));
const summary = [];
for (const k of t.keys) {
  const x = (!lawOnly && L.own[k.midi]) || L.law[k.midi];
  const np = k.partials.length;
  let amps, th;
  const nu = nodeOf(k.midi);
  if (MODEL === 'phys' || MODEL === 'stulov') {
    th = MODEL === 'stulov' ? unpackS(x, k.midi) : unpack(x, k.midi);
    const N = Math.min(160, Math.max(np + 8, Math.ceil(np * 1.3)));
    const s = stringOf(k, N), u = unisonOf(k.midi, s.f0);
    amps = nu.map(lu => simulate({ f: s.f, t60: s.t60, Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, ...(MODEL === 'stulov' ? { alpha: th.alpha } : { eps: th.eps, tau0: th.tau0 }), v0: Math.exp(lu), dt: 2e-7, keepForce: false, account: false }).amp);
  } else {
    const [lt0, al, q] = x, T0 = Math.exp(lt0);
    const S = (h, T) => -10 * q * Math.log10(1 + (2 * Math.PI * h * T) ** 2);
    th = { T0, al, q };
    amps = nu.map(G => k.partials.map(p => 10 ** ((G + S(p[0], T0 * 10 ** (-al * G / 20)) - S(p[0], T0)) / 20)));
  }
  const rows = [];
  const [so, bo, po, cs, al, q] = k.excitation;
  const oldLaw = (hz, v) => { if (cs > 0) { const S = (h, T) => -10 * q * Math.log10(1 + (2 * Math.PI * h * T) ** 2); const G = so * (v - vref), T = cs * 10 ** (-al * G / 20); return G + S(hz, T) - S(hz, cs); } return so * (v - vref) + bo * (hz / 1000) ** po * Math.log2(Math.max(v, 1 / 128) / vref); };
  const shifts = [];
  k.partials.forEach((p, j) => {
    const ref = amps[8][j];
    const g = amps.map(a => r2(Math.max(-150, Math.min(150, 20 * Math.log10(a[j] / ref)))));
    rows.push(g);
    const ok = readable(k.midi, j + 1);
    let d = 0, c = 0; ok.forEach((o, i) => { if (o) { d += oldLaw(p[0], (i + 1) / 16) - g[i]; c++; } });
    shifts.push(d / c);
  });
  summary.push(`${k.midi}: ${MODEL !== 'old' ? `m ${(th.m * 1e3).toFixed(1)} g K ${th.K.toExponential(1)} p ${th.p.toFixed(2)} x0 ${th.x0.toFixed(3)}` : `T0 ${(th.T0 * 1e6).toFixed(0)} us alpha ${th.al.toFixed(2)} q ${th.q.toFixed(1)}`}; f1 gain layer 1/16: ${rows[0][0]}/${rows[0][15]} dB; level shift mean ${(shifts.reduce((a, b) => a + b, 0) / np).toFixed(1)} dB`);
  // write: the grid after the excitation, the levels moved
  const head = `"midi":${k.midi},"role":"${k.role}"`;
  const at = text.indexOf(head);
  const e1 = text.indexOf(']', text.indexOf('"excitation":[', at)) + 1;
  const h0 = text.indexOf('"hammer":', at), nextKey = text.indexOf('"midi":', at + head.length);
  if (h0 > 0 && (nextKey < 0 || h0 < nextKey)) throw Error('key ' + k.midi + ' already has a hammer grid');
  text = text.slice(0, e1) + `,"hammer":${JSON.stringify(rows)}` + text.slice(e1);
  const p0 = text.indexOf('"partials":', at), p1 = text.indexOf(',"body":', p0);
  let seg = text.slice(p0, p1), count = 0;
  seg = seg.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),((?:\[[^\[\]]*\],?)+)\]/g, (m0, hz, lv, vel, modes) => `[${hz},${r2(+lv + shifts[count++])},${vel},${modes}]`);
  if (count !== np) throw Error('key ' + k.midi);
  text = text.slice(0, p0) + seg + text.slice(p1);
}
fs.writeFileSync(file, text);
console.error(summary.join('\n'));
