// LIVE.md pass 6, step 1: checks of hammer-sim.mjs against the physics
// before anything is fitted. usage: node hammer-verify.mjs
import fs from 'node:fs';
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
const T = JSON.parse(fs.readFileSync(new URL('../../../../instrument/tables/note-grand.json', import.meta.url)));
const key = m => T.keys.find(k => k.midi === m);
const db = x => 20 * Math.log10(x + 1e-300);
function base(midi, N, extra = {}) {
  const s = stringOf(key(midi), N), u = unisonOf(midi, s.f0);
  return { f: s.f, t60: s.t60, Ms: u.Ms, x0: 0.12, mH: 8e-3, K: 1e9, p: 2.5, eps: 0.5, tau0: 2e-6, ...extra };
}
const C4 = { mH: 2.97e-3, K: 4.5e9, p: 2.5 }; // Chaigne & Askenfelt's C4 hammer
console.log('1. energy account (C4 string, C&A hammer, eps 0.5): in = out + string + felt + string loss');
for (const v0 of [0.5, 1, 2, 4]) {
  const r = simulate({ ...base(60, 60, C4), v0 });
  const e = r.energy, lhs = e.hammerIn + e.stringStart, rhs = e.hammerOut + e.string + e.felt + e.damp;
  console.log(`  v0 ${v0} m/s: in ${(lhs*1e3).toFixed(4)} mJ, out ${(e.hammerOut*1e3).toFixed(4)}, string ${(e.string*1e3).toFixed(4)}, felt ${(e.felt*1e3).toFixed(4)}, loss ${(e.damp*1e3).toFixed(5)}; imbalance ${((lhs-rhs)/lhs*100).toFixed(3)} %; contacts ${r.contacts.map(c=>((c[1]-c[0])*1e3).toFixed(2)).join('+')} ms; rebound ${r.vOut.toFixed(2)} m/s`);
}
console.log('   with no felt loss (eps 0) the felt must give back all it took:');
for (const v0 of [1, 4]) { const r = simulate({ ...base(60, 60, C4), eps: 0, v0 }); const e = r.energy; console.log(`  v0 ${v0}: felt ${(e.felt/e.hammerIn*100).toFixed(4)} % of the input; imbalance ${(((e.hammerIn) - e.hammerOut - e.string - e.felt - e.damp)/e.hammerIn*100).toFixed(3)} %`); }
console.log('2. contact time against velocity (first contact, ms) and the peak force (N)');
for (const [nm, m, h] of [['C2', 36, { mH: 4.9e-3, K: 4e8, p: 2.3 }], ['C4', 60, C4], ['C7', 96, { mH: 2.2e-3, K: 2.3e11, p: 3.0 }]]) {
  const row = [0.5, 1, 2, 4, 6].map(v0 => { const r = simulate({ ...base(m, Math.min(120, Math.floor(18000 / stringOf(key(m), 1).f0)), h), v0 }); return `${v0}:${((r.contacts[0][1] - r.contacts[0][0]) * 1e3).toFixed(2)}/${Math.max(...r.F).toFixed(0)}N/${r.contacts.length}c`; });
  console.log(`  ${nm}: ` + row.join('  '));
}
console.log('3. the comb: x0 = 1/8 (C4, 40 modes): partials 8, 16, 24, 32 vanish');
{ const r = simulate({ ...base(60, 40, C4), x0: 1 / 8, v0: 2 }); console.log('  ' + r.amp.map((a, i) => `${i + 1}:${db(a / r.amp[0]).toFixed(0)}`).join(' ')); }
console.log('4. convergence: step (C4 v 4 m/s, partial levels re dt = 0.05 us, max |dB| over partials 1-40)');
{ const ref = simulate({ ...base(60, 60, C4), v0: 4, dt: 5e-8 });
  for (const dt of [1e-6, 5e-7, 2e-7, 1e-7]) { const r = simulate({ ...base(60, 60, C4), v0: 4, dt }); let mx = 0; for (let i = 0; i < 40; i++) mx = Math.max(mx, Math.abs(db(r.amp[i]) - db(ref.amp[i]))); console.log(`  dt ${dt * 1e6} us: ${mx.toFixed(3)} dB`); } }
console.log('   mode count (partials 1-30 re 120 modes)');
{ const ref = simulate({ ...base(60, 120, C4), v0: 4 });
  for (const N of [30, 45, 60, 90]) { const r = simulate({ ...base(60, N, C4), v0: 4 }); let mx = 0; for (let i = 0; i < 30; i++) mx = Math.max(mx, Math.abs(db(r.amp[i]) - db(ref.amp[i]))); console.log(`  ${N} modes: ${mx.toFixed(3)} dB`); } }
console.log('5. the energy account converges with the step (C4, 4 m/s, eps 0.5, tau0 10 us)');
for (const dt of [4e-7, 2e-7, 1e-7, 5e-8]) { const r = simulate({ ...base(60, 60, C4), v0: 4, dt, tau0: 1e-5 }); const e = r.energy; console.log(`  dt ${(dt * 1e6).toFixed(2)} us: imbalance ${((e.hammerIn - e.hammerOut - e.string - e.felt - e.damp) / e.hammerIn * 100).toFixed(4)} %, felt loss ${(e.felt / e.hammerIn * 100).toFixed(2)} %`); }
console.log('6. a light hammer on a heavy string leaves once; a heavy hammer on a light string meets it again (C7 string)');
for (const mH of [2e-3, 10e-3, 30e-3]) { const r = simulate({ ...base(96, 12, { K: 2.3e11, p: 3 }), mH, v0: 3 }); console.log(`  m ${mH * 1e3} g: contacts ${r.contacts.map(c => ((c[1] - c[0]) * 1e3).toFixed(2)).join(' + ')} ms`); }
// pass 7: Stulov's measured hammers (Stulov 2009, eq. 9, key n = midi - 20;
// eps read as linear in n: the printed n^2 passes 1 at n = 11) and the
// slow-loading limit against the full hereditary law at a fine step.
const stulov = midi => { const n = midi - 20, p = 3.7 + 0.015 * n, eps = 0.9894 + 8.8e-5 * n, tau = (2.72 - 0.02 * n + 9e-5 * n * n) * 1e-6;
  return { mH: (11.074 - 0.074 * n + 1e-4 * n * n) * 1e-3, p, K: 183 * Math.exp(0.045 * n) * 1e3 ** p, eps, tau0: tau, alpha: eps * tau / (1 - eps) }; };
console.log('7. Stulov\'s hammers: the full hereditary law (dt 0.02 us) against its slow limit (dt 0.2 us), partials 1-30, max |dB|; contact ms');
for (const midi of [33, 60, 84]) {
  const h = stulov(midi), N = Math.min(60, key(midi).partials.length + 10), b0 = base(midi, N, {});
  for (const v0 of [0.5, 4]) {
    const full = simulate({ ...b0, mH: h.mH, K: h.K, p: h.p, eps: h.eps, tau0: h.tau0, v0, dt: 2e-8, keepForce: false });
    const slow = simulate({ ...b0, mH: h.mH, K: h.K, p: h.p, alpha: h.alpha, v0, dt: 2e-7, keepForce: false });
    let mx = 0; for (let i = 0; i < Math.min(30, N); i++) mx = Math.max(mx, Math.abs(db(full.amp[i]) - db(slow.amp[i])));
    console.log(`  midi ${midi} (m ${(h.mH * 1e3).toFixed(2)} g, p ${h.p.toFixed(2)}, alpha ${(h.alpha * 1e3).toFixed(3)} ms) v ${v0}: ${mx.toFixed(2)} dB; contact ${((full.contacts[0][1] - full.contacts[0][0]) * 1e3).toFixed(2)} / ${((slow.contacts[0][1] - slow.contacts[0][0]) * 1e3).toFixed(2)} ms`);
  }
}
