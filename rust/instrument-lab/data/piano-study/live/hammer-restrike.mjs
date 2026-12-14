// LIVE.md pass 6, step 4: how good is the first-order restrike rule?
// A key struck at speed v1 from rest rings freely for a gap; the hammer
// then strikes again at speed v2 into the moving string (it touches at the
// gap's end). The second strike's own excitation is each mode's complex
// amplitude after it minus the free motion it would have had without it.
// Rules compared, per partial (amplitude error, dB, power mean over the
// partials that carry 99 % of the strike's energy):
//   naive:       the strike from rest at v2 (what the voice did before)
//   first order: the strike from rest at v2 - (the string's velocity at the
//                strike point at that instant), the relative speed
// usage: node hammer-restrike.mjs [midi] [v1] [v2]
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { keyOf } from './hammer-data.mjs';
import { unpack, x0Law, TAU0 } from './hammer-fit.mjs';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
const here = fileURLToPath(new URL('.', import.meta.url));
const midi = +(process.argv[2] ?? 57), v1 = +(process.argv[3] ?? 2.5), v2 = +(process.argv[4] ?? 2.5);
const law = JSON.parse(fs.readFileSync(here + 'hammer-law-phys.json'));
const th = unpack(law.own[midi] ?? law.law[midi], midi);
const key = keyOf(midi), N = Math.min(120, key.partials.length + 10);
const s = stringOf(key, N), u = unisonOf(midi, s.f0);
const base = { f: s.f, t60: s.t60, Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, eps: th.eps, tau0: TAU0, dt: 2e-7, keepForce: false, account: false };
const phi = s.f.map((_, i) => Math.sin((i + 1) * Math.PI * th.x0));
const w = s.f.map(f => 2 * Math.PI * f), sg = s.t60.map(t => 3 * Math.LN10 / t);
// free state at time t from complex amplitudes z (q = Re(z e^{(i w - s) t}))
const stateAt = (re, im, t) => { const q = [], qd = []; for (let i = 0; i < N; i++) { const e = Math.exp(-sg[i] * t), c = Math.cos(w[i] * t), sn = Math.sin(w[i] * t); const zr = e * (re[i] * c - im[i] * sn), zi = e * (re[i] * sn + im[i] * c); q.push(zr); qd.push(-sg[i] * zr - w[i] * zi); } return { q, qd }; };
const first = simulate({ ...base, v0: v1 });
const restE = r => r.amp.map(a => a * a);
const db = (a, b) => 20 * Math.log10((a + 1e-30) / (b + 1e-30));
const rows = [];
const period = 1 / s.f[0];
for (const gap of [0.05, 0.1, 0.2].flatMap(g => [0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875].map(f => g + f * period))) {
  const st = stateAt(first.re, first.im, gap);
  const ydot = st.qd.reduce((a, v, i) => a + v * phi[i], 0);
  const second = simulate({ ...base, v0: v2, q0: st.q, qd0: st.qd });
  // the new strike's own amplitudes: after minus the free motion, at the gap's end
  const after = stateAt(second.re, second.im, 0); // second's amplitudes are referred to its own start
  const exc = [], ez = []; for (let i = 0; i < N; i++) { const dq = after.q[i] - st.q[i], dqd = after.qd[i] - st.qd[i]; exc.push(Math.hypot(dq, (dqd + sg[i] * dq) / w[i])); ez.push([dq, -(dqd + sg[i] * dq) / w[i]]); }
  const nv = simulate({ ...base, v0: v2 }), naive = nv.amp;
  // the complex error of the naive rule: the new strike's mode amplitude (with
  // its phase) against a strike from rest at v2, energy-weighted, dB re the strike
  let ce = 0, ct = 0; for (let i = 0; i < N; i++) { const zr = [nv.re[i], nv.im[i]]; ce += (ez[i][0] - zr[0]) ** 2 + (ez[i][1] - zr[1]) ** 2; ct += ez[i][0] ** 2 + ez[i][1] ** 2; }
  const complexErr = 10 * Math.log10(ce / ct);
  const vr = Math.max(0.05, v2 - ydot);
  const fo = simulate({ ...base, v0: vr }).amp;
  const E = exc.map(a => a * a), tot = E.reduce((a, b) => a + b, 0);
  const ord = E.map((e, i) => i).sort((a, b) => E[b] - E[a]); let acc = 0; const keep = [];
  for (const i of ord) { if (acc > 0.99 * tot) break; acc += E[i]; keep.push(i); }
  const err = amp => Math.sqrt(keep.reduce((a, i) => a + db(amp[i], exc[i]) ** 2, 0) / keep.length);
  const lvl = amp => 10 * Math.log10(amp.reduce((a, x) => a + x * x, 0) / tot);
  rows.push({ gap, ydot, vr, naive: err(naive), fo: err(fo), naiveE: lvl(naive), foE: lvl(fo), complexErr });
}
console.log(`key ${midi}, first strike ${v1} m/s, second ${v2} m/s; hammer ${(th.m * 1e3).toFixed(1)} g p ${th.p.toFixed(2)}`);
console.log('gap ms | string speed at x0 m/s | relative speed | rms partial error dB: naive / first order | energy error dB: naive / first order | naive complex error dB re the strike');
for (const r of rows) console.log(`${(r.gap * 1e3).toFixed(1).padStart(6)} | ${r.ydot.toFixed(3).padStart(7)} | ${r.vr.toFixed(2)} | ${r.naive.toFixed(2)} / ${r.fo.toFixed(2)} | ${r.naiveE.toFixed(2)} / ${r.foE.toFixed(2)} | ${r.complexErr.toFixed(1)}`);
const m = k => Math.sqrt(rows.reduce((a, r) => a + r[k] ** 2, 0) / rows.length);
console.log(`rms over gaps: partials naive ${m('naive').toFixed(2)} dB, first order ${m('fo').toFixed(2)} dB; energy naive ${m('naiveE').toFixed(2)}, first order ${m('foE').toFixed(2)}`);
