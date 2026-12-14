// LIVE.md pass 8, item 3: does restrike physics explain the repeated
// passage? The score's passage (piano_live score B): C5 then A3, layers
// 3 7 11 15 15 11 7 3, 0.25 s apart, each held 0.2 s (the damper lands at
// the key up, 50 ms before the next strike). Each key's string is carried
// from strike to strike in the simulation (hammer-sim: Stulov's measured
// hammer without its rate term, the layers' fitted speeds), against fresh
// strikes simply added to the carried motion (what the voice does).
// Between strikes each mode decays at its table T60, and after the key up
// (plus the damper's delay and landing) at the table's felt rate on top.
// Heard: each mode's energy over 20-250 ms after each strike, weighted so a
// strike from rest at the reference velocity gives the table's own partial
// levels (the board and mics); passage level = the sum, centroid = the
// energy-weighted frequency.
// usage: node hammer-passage.mjs
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { keyOf } from './hammer-data.mjs';
import { stulovOf, unpackS } from './hammer-fit.mjs';
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const LS = JSON.parse(fs.readFileSync(here + 'hammer-law-stulov.json'));
const speed = L => Math.exp(LS.speeds[L - 1]);
const LAYERS = [3, 7, 11, 15, 15, 11, 7, 3], GAP = 0.25, HELD = 0.2;
for (const midi of [72, 57]) {
  const key = keyOf(midi), np = key.partials.length, N = Math.min(120, Math.ceil(np * 1.5) + 8);
  const c = stulovOf(midi); const th = unpackS([c[0], c[1], c[2], Math.log(1e-6)], midi);
  const s = stringOf(key, N), u = unisonOf(midi, s.f0);
  const w = s.f.map(f => 2 * Math.PI * f), sg = s.t60.map(t => 3 * Math.LN10 / t);
  const felt = s.f.map((_, i) => key.damper.partials[i] ?? key.damper.partials[key.damper.partials.length - 1]);
  const sim = (v0, q0, qd0) => simulate({ f: s.f, t60: s.t60, Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, v0, q0, qd0, dt: 2e-7, keepForce: false, account: false });
  // radiation weights: a fresh strike at the reference layer (9) gives the table's levels
  const ref = sim(speed(9));
  const wgt = s.f.map((_, i) => (i < np ? 10 ** (key.partials[i][1] / 10) / (ref.amp[i] ** 2 + 1e-300) : 0));
  // complex state z (q = Re z e^{i w t}) carried; evolve over dt with extra decay rate r
  const evolve = (z, dt, extra) => z.map(([a, b], i) => { const e = Math.exp(-(sg[i] + extra[i]) * dt), cs = Math.cos(w[i] * dt), sn = Math.sin(w[i] * dt); return [e * (a * cs - b * sn), e * (a * sn + b * cs)]; });
  const toQ = z => ({ q: z.map(([a]) => a), qd: z.map(([a, b], i) => -sg[i] * a - w[i] * b) });
  const fromSim = r => s.f.map((_, i) => [r.re[i], r.im[i]]);
  const heard = z => { // energy over 20-250 ms after this strike, per mode
    return z.map(([a, b], i) => { const A2 = a * a + b * b, r = 2 * sg[i]; return wgt[i] * A2 * (Math.exp(-r * 0.02) - Math.exp(-r * 0.25)) / r; }); };
  const zero = s.f.map(() => [0, 0]), none = s.f.map(() => 0);
  let zp = zero, zn = zero; const out = { phys: [], naive: [] };
  for (const L of LAYERS) {
    // physical: the hammer meets the carried string
    const st = toQ(zp); const rp = sim(speed(L), st.q, st.qd); zp = fromSim(rp);
    // naive: a fresh strike added
    const rf = sim(speed(L)); zn = zn.map(([a, b], i) => [a + rf.re[i], b + rf.im[i]]);
    out.phys.push(heard(zp)); out.naive.push(heard(zn));
    // to the next strike: free while held, then the felt (after its delay and landing)
    const tf = HELD + key.damper.delay_s + 0.5 * key.damper.landing_s, td = GAP - tf;
    zp = evolve(evolve(zp, tf, none), td, felt); zn = evolve(evolve(zn, tf, none), td, felt);
  }
  const sum = E => E.reduce((t, e) => t + e.reduce((a, b) => a + b, 0), 0);
  const cen = E => { let a = 0, b = 0; for (const e of E) e.forEach((x, i) => { a += x * s.f[i]; b += x; }); return a / b; };
  const per = LAYERS.map((L, j) => `${L}: ${(10 * Math.log10(out.phys[j].reduce((a, b) => a + b, 0) / out.naive[j].reduce((a, b) => a + b, 0))).toFixed(2)}`);
  console.log(`key ${midi}: passage level, carried string re fresh strikes added ${(10 * Math.log10(sum(out.phys) / sum(out.naive))).toFixed(2)} dB; centroid ${cen(out.phys).toFixed(0)} against ${cen(out.naive).toFixed(0)} Hz; per strike (layer: dB) ${per.join('  ')}`);
}
