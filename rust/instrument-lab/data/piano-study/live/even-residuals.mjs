// LIVE.md pass 11, step 6: each fitted key's own character against the even
// law, kept as data (not played). Per fitted key:
//   level  the key's partials' energy over 0.03-0.1 s as its refit tables
//          give it, minus the law's at that key (even-law.mjs E0, both
//          tables' modes summed coherently), energy-weighted over partials;
//          then the median over the fitted keys taken off (the engine's
//          calibration against the law's), dB;
//   tilt   the slope of that per-partial difference against log2 frequency
//          (weights sqrt of the energy), dB per octave;
//   early / middle / late
//          the RECORDING's trajectory against the law's RENDER (decay-guard
//          windows, each window against the partial's own first; the two
//          channels' mean; weighted by the recording's first-0.4 s energy;
//          windows within 10 dB of the floor skipped), recording minus law,
//          dB: + means the recorded key holds on longer than the law.
// usage: node even-residuals.mjs <tables today> <tables of the law> <render tag of the law> [out.json]
import fs from 'node:fs';
import { takeBands } from './decay-fit.mjs';
import { WIN } from './decay-guard.mjs';
import { partialsOf } from './harm.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const A = here + '../../../../../artifacts/piano-live/';
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const db = x => 10 * Math.log10(x + 1e-30);
const [bF, lF, tag, outF] = process.argv.slice(2);
const Tb = JSON.parse(fs.readFileSync(bF)), Tl = JSON.parse(fs.readFileSync(lF));
const E0 = p => { let e = 0, n = 0; for (let t = 0.03; t < 0.1; t += 0.0025) { let re = 0, im = 0; for (const m of p.slice(3)) { const a = m[2] * Math.exp(-6.908 * t / m[1]), w = 2 * Math.PI * m[0] * t + m[3]; re += a * Math.cos(w); im += a * Math.sin(w); } e += re * re + im * im; n++; } return p[1] + 10 * Math.log10(e / n + 1e-30); };
const G = [['early', [1, 2, 3]], ['middle', [4, 5]], ['late', [6]]];
const out = {};
for (const k of Tb.keys.filter(x => x.role === 'fitted').map(x => x.midi)) {
  const b = Tb.keys.find(x => x.midi === k), l = Tl.keys.find(x => x.midi === k);
  let sw = 0, se = 0; const tl = [];
  b.partials.forEach((p, j) => { if (!l.partials[j] || p[0] >= 16000) return; const eb = E0(p), d = eb - E0(l.partials[j]), w = 10 ** (eb / 10); sw += w; se += w * d; tl.push([Math.log2(p[0]), d, Math.sqrt(w)]); });
  let sx = 0, sy = 0, sxx = 0, sxy = 0, sn = 0; tl.forEach(([x, y, w]) => { sn += w; sx += w * x; sy += w * y; sxx += w * x * x; sxy += w * x * y; });
  const ps = partialsOf(k).filter(p => p.hz < 16000), r = takeBands(A + `ref16/${nm(k)}v9.wav`, ps), e = takeBands(A + `p8/n/${tag}-voice-${k}-9.wav`, ps);
  const win = (bb, c, j) => WIN.map(([a, z]) => { let s = 0, n = 0; bb.t.forEach((t, i) => { if (t >= a && t < z) { s += bb.EC[c][j][i]; n++; } }); return n ? s / n : NaN; });
  const share = ps.map((_, j) => [0, 1].reduce((a, c) => a + win(r, c, j).slice(0, 4).reduce((s, x) => s + (x || 0), 0), 0)), tot = share.reduce((a, x) => a + x, 0);
  const g = {}; for (const [name, wins] of G) { let s = 0, w = 0; for (let c = 0; c < 2; c++) ps.forEach((_, j) => { const R = win(r, c, j), E = win(e, c, j); for (const i of wins) { if (!(R[i] > 0 && E[i] > 0 && R[0] > 0 && E[0] > 0) || db(R[i]) < db(r.floorC[c][j]) + 10) continue; s += share[j] / tot * ((db(R[i]) - db(R[0])) - (db(E[i]) - db(E[0]))); w += share[j] / tot; } }); g[name] = w ? +(s / w).toFixed(2) : null; }
  out[nm(k)] = { midi: k, level: se / sw, tilt: +((sn * sxy - sx * sy) / (sn * sxx - sx * sx)).toFixed(2), ...g };
}
const med = Object.values(out).map(o => o.level).sort((a, b) => a - b)[Object.keys(out).length >> 1];
for (const o of Object.values(out)) o.level = +(o.level - med).toFixed(2);
const text = JSON.stringify({ about: 'pass 11: each fitted key against the even law (level dB re the median key, tilt dB/oct, early/middle/late dB recording minus law: + holds on longer); data, not played', calibration_median_db: +med.toFixed(2), keys: out }, null, 1);
if (outF) fs.writeFileSync(outF, text);
console.log(Object.entries(out).map(([n, o]) => `${n.padEnd(4)} ${String(o.level).padStart(6)} ${String(o.tilt).padStart(6)} ${String(o.early).padStart(6)} ${String(o.middle).padStart(6)} ${String(o.late).padStart(6)}`).join('\n'));
