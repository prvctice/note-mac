// LIVE.md pass 10, B.2: what a felt strip between hammer and string does.
// Stulov's measured hammer (without its rate term) on the key's own string
// at the laptop's layer (11, 1.98 m/s by the fitted speeds), with and
// without a strip of wool felt in series (hammer-sim.mjs `strip`):
//   force = A E [(u/d)^q + alpha d/dt (u/d)^q]
// Felt material (Kartofelev and Stulov, Forum Acusticum 2014, felt pads cut
// from piano hammers): static Young's modulus 0.6 MPa, hereditary
// amplitude 0.96, relaxation 10 us, so alpha = 0.96 * 10 us / 0.04 = 0.24 ms.
// ESTIMATES (no measurement found for a practice strip): the strip's
// modulus (a loose strip is softer than pressed hammer felt: 0.1-0.6 MPa
// tried), its exponent q (2-3, the felt range), thickness d (2-3 mm), and
// the pressed area A under the hammer's crown (10 mm x 10 mm).
// Heard spectrum: each partial's simulated amplitude times its table level
// at the reference (so the bare strike is the tables' spectrum); reported:
// contact time, the change of the partials at 1, 2, 4 and 8 kHz, of the
// fundamental, and of the share of energy above 2 kHz.
// usage: node strip-study.mjs
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { keyOf } from './hammer-data.mjs';
import { stulovOf, unpackS } from './hammer-fit.mjs';
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const LS = JSON.parse(fs.readFileSync(here + 'hammer-law-stulov.json'));
const v11 = Math.exp(LS.speeds[10]);
const db = x => 10 * Math.log10(x + 1e-30);
const STRIPS = [null, ...[0.6, 0.3, 0.1].flatMap(E => [[2, 3e-3], [3, 3e-3], [2, 2e-3]].map(([q, d]) => ({ E: E * 1e6, q, d, A: 1e-4, alpha: 2.4e-4 })))];
for (const midi of [36, 60, 84]) {
  const key = keyOf(midi), np = key.partials.length, N = Math.min(140, Math.ceil(np * 1.4) + 8);
  const c = stulovOf(midi), th = unpackS([c[0], c[1], c[2], Math.log(1e-6)], midi), s = stringOf(key, N), u = unisonOf(midi, s.f0);
  const run = strip => simulate({ f: s.f, t60: s.t60, Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, v0: v11, dt: 2e-7, keepForce: false, account: false, strip: strip ?? undefined });
  const base = run(null), w = key.partials.map((p, i) => 10 ** (p[1] / 10) / (base.amp[i] ** 2 + 1e-300));
  const heard = r => key.partials.map((p, i) => w[i] * r.amp[i] ** 2);
  const share = e => db(e.reduce((a, x, i) => a + (key.partials[i][0] >= 2000 ? x : 0), 0)) - db(e.reduce((a, x) => a + x, 0));
  const tot = e => db(e.reduce((a, x) => a + x, 0));
  const hb = heard(base), sb = share(hb), lb = tot(hb);
  console.log(`\nkey ${midi} (f0 ${s.f0.toFixed(0)} Hz), ${v11.toFixed(2)} m/s; bare: contact ${((base.contacts[0][1] - base.contacts[0][0]) * 1e3).toFixed(2)} ms, share above 2 kHz ${sb.toFixed(1)} dB`);
  for (const st of STRIPS.slice(1)) {
    const r = run(st), h = heard(r);
    const at = hz => { const i = key.partials.findIndex(p => p[0] >= hz); return i >= 0 ? (db(r.amp[i] ** 2) - db(base.amp[i] ** 2)).toFixed(1) : '-'; };
    const ct = r.contacts.length ? ((r.contacts[r.contacts.length - 1][1] - r.contacts[0][0]) * 1e3).toFixed(2) : '-';
    console.log(`  strip E ${(st.E / 1e6).toFixed(1)} MPa q ${st.q} d ${st.d * 1e3} mm: contact ${ct} ms; partials at 1/2/4/8 kHz ${at(1000)}/${at(2000)}/${at(4000)}/${at(8000)} dB; fundamental ${(db(r.amp[0] ** 2) - db(base.amp[0] ** 2)).toFixed(1)} dB; level ${(tot(h) - lb).toFixed(1)} dB; share above 2 kHz ${(share(h) - sb).toFixed(1)} dB`);
  }
}
