// LIVE.md pass 8, item 5: the Hammer knob as voicing. A voiced hammer's felt
// is stiffer or softer; at the same loudness (the fundamental held by
// adjusting the strike speed) how much brighter does it make each partial?
// Stulov's measured hammer (alpha 0, pass 7) on the key's own string, the
// felt's static stiffness Q0 scaled by c; the speed found so partial 1's
// amplitude equals the unvoiced strike at the laptop's layer (11). Heard
// spectrum: each partial's simulated amplitude times its table level's
// ratio at the reference (so the unvoiced strike is the tables' spectrum);
// centroid over the first 60 ms is approximated by the energy-weighted
// frequency of the partials' initial amplitudes.
// usage: node voicing.mjs
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { keyOf } from './hammer-data.mjs';
import { stulovOf, unpackS } from './hammer-fit.mjs';
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const LS = JSON.parse(fs.readFileSync(here + 'hammer-law-stulov.json'));
const v11 = Math.exp(LS.speeds[10]);
for (const midi of [36, 60, 84]) {
  const key = keyOf(midi), np = key.partials.length, N = Math.min(140, Math.ceil(np * 1.4) + 8);
  const c = stulovOf(midi), s = stringOf(key, N), u = unisonOf(midi, s.f0);
  const run = (cK, v0) => { const th = unpackS([c[0], c[1] + Math.log(cK), c[2], Math.log(1e-6)], midi); return simulate({ f: s.f, t60: s.t60, Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, v0, dt: 2e-7, keepForce: false, account: false }).amp; };
  const base = run(1, v11), wgt = key.partials.map((p, i) => 10 ** (p[1] / 20) / base[i]);
  const heard = a => a.slice(0, np).map((x, i) => x * wgt[i]);
  const cen = a => { let n = 0, d = 0; a.forEach((x, i) => { n += x * x * s.f[i]; d += x * x; }); return n / d; };
  const c0 = cen(heard(base)), rows = [];
  for (const cK of [0.25, 0.5, 2, 4, 8, 16]) {
    // speed for the same fundamental: bisection in log speed
    let lo = Math.log(v11) - 3, hi = Math.log(v11) + 3;
    for (let it = 0; it < 30; it++) { const mid = 0.5 * (lo + hi); if (run(cK, Math.exp(mid))[0] > base[0]) hi = mid; else lo = mid; }
    const a = run(cK, Math.exp(0.5 * (lo + hi))), h = heard(a), b = heard(base);
    const dB = i => 20 * Math.log10(h[i] / b[i]);
    const at = hz => { const i = s.f.findIndex(f => f >= hz); return i >= 0 && i < np ? dB(i).toFixed(1) : '-'; };
    rows.push(`Q0 x${cK}: centroid x${(cen(h) / c0).toFixed(2)}, speed x${(Math.exp(0.5 * (lo + hi)) / v11).toFixed(2)}; partials at 1/2/4/8 kHz ${at(1000)}/${at(2000)}/${at(4000)}/${at(8000)} dB`);
  }
  console.log(`key ${midi} (layer 11, ${v11.toFixed(2)} m/s; unvoiced centroid ${c0.toFixed(0)} Hz):\n  ` + rows.join('\n  '));
}
