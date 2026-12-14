// LIVE.md pass 10, item 3: the Hammer knob as voicing, baked.
// A voiced hammer's felt is stiffer or softer. For every key: Stulov's
// measured hammer (without its rate term, which the recordings reject,
// pass 7) on the key's own string (the tables' partials, the unison prior,
// x0's law), struck at the laptop's layer (11, its fitted speed); the felt's
// static stiffness Q0 a quarter and four times (the Hammer knob's ends),
// the speed each time found so the fundamental's amplitude is unchanged
// (fixed loudness). Each partial's change, dB per octave of stiffness,
// softer and harder (the secant to each end, so the ends are the
// simulation's own):
//   soft = (dB(Q0) - dB(Q0 / 4)) / 2,  hard = (dB(4 Q0) - dB(Q0)) / 2
// written into each key as "voicing": [[soft, hard], ...] (one per partial),
// and the contact's change the same way, octaves per octave, as
// "voicing_contact": [soft, hard] (the knock follows it).
// The voice moves a partial by soft * h (h < 0) or hard * h (h > 0), h the
// voicing in octaves of stiffness.
// Pass 10, B.3: --strip=E,q,d (MPa, exponent, mm) also bakes a felt strip
// between hammer and strings (hammer-sim's series layer; strip-study.mjs
// for its sources and estimates) as a grid: thickness 1/4, 1/2, 3/4 and 1
// of d, each struck at the fitted speeds of layers 5, 9, 13 and 16. Per
// partial, its change against the bare hammer at the same speed, written
// as "strip": [[16 dB values: thickness-major], ...]; and per key the
// strip's lengthening of the contact (first touch to last release), octaves,
// as "strip_contact": [16 values]. Level, brightness and all: what the
// simulation gives (the treble's level is its unverified estimate).
// usage: node voicing-bake.mjs <note-grand.json to edit> [--strip=E,q,d[,hyst]]
// (hyst: the strip's unloading exponent over its loading one, hammer-sim.mjs)
import fs from 'node:fs';
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { stulovOf, unpackS } from './hammer-fit.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const LS = JSON.parse(fs.readFileSync(here + 'hammer-law-stulov.json'));
const v11 = Math.exp(LS.speeds[10]);
const file = process.argv[2], SA = process.argv.find(a => a.startsWith('--strip='));
const STRIP = SA ? (([E, q, d, hyst]) => ({ E: E * 1e6, q, d: d * 1e-3, A: 1e-4, alpha: 2.4e-4, hyst: hyst ?? 1 }))(SA.slice(8).split(',').map(Number)) : null; let text = fs.readFileSync(file, 'utf8'); const t = JSON.parse(text);
const r2 = x => Number(x.toFixed(2));
const THICK = [0.25, 0.5, 0.75, 1], VEL = [4, 8, 12, 15].map(i => Math.exp(LS.speeds[i]));
for (const k of t.keys) {
  const np = k.partials.length, N = Math.min(140, Math.ceil(np * 1.4) + 8);
  const c = stulovOf(k.midi), s = stringOf(k, N), u = unisonOf(k.midi, s.f0);
  const sim = (cK, v0, strip) => { const th = unpackS([c[0], c[1] + Math.log(cK), c[2], Math.log(1e-6)], k.midi); return simulate({ f: s.f, t60: s.t60, Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, v0, dt: 4e-7, keepForce: false, account: false, strip }); };
  const run = (cK, v0, strip) => sim(cK, v0, strip).amp;
  const span = r => (r.contacts.length ? r.contacts[r.contacts.length - 1][1] - r.contacts[0][0] : NaN);
  const baseR = sim(1, v11), base = baseR.amp;
  const at = cK => { let lo = Math.log(v11) - 3, hi = Math.log(v11) + 3; for (let it = 0; it < 28; it++) { const mid = 0.5 * (lo + hi); if (run(cK, Math.exp(mid))[0] > base[0]) hi = mid; else lo = mid; } return sim(cK, Math.exp(0.5 * (lo + hi))); };
  const softR = at(0.25), hardR = at(4), soft = softR.amp, hard = hardR.amp;
  const db = (a, b) => 20 * Math.log10((a + 1e-30) / (b + 1e-30));
  const rows = k.partials.map((_, j) => [r2(Math.max(-40, Math.min(40, db(base[j], soft[j]) / 2))), r2(Math.max(-40, Math.min(40, db(hard[j], base[j]) / 2)))]);
  const vcontact = [Math.log2(span(baseR) / span(softR)) / 2, Math.log2(span(hardR) / span(baseR)) / 2].map(x => Number(Math.max(-4, Math.min(4, x)).toFixed(3)));
  const head = `"midi":${k.midi},"role":"${k.role}"`, a0 = text.indexOf(head);
  const nextKey = text.indexOf('"midi":', a0 + head.length), v0 = text.indexOf('"voicing":', a0);
  if (v0 > 0 && (nextKey < 0 || v0 < nextKey)) throw Error('key ' + k.midi + ' already has a voicing');
  const e1 = text.indexOf(']', text.indexOf('"excitation":[', a0)) + 1;
  let stripRows = null, contactRow = null;
  if (STRIP) {
    stripRows = k.partials.map(() => []); contactRow = [];
    const full = (cK, v0, strip) => { const th = unpackS([c[0], c[1], c[2], Math.log(1e-6)], k.midi); return simulate({ f: s.f, t60: s.t60, Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, v0, dt: 4e-7, keepForce: false, account: false, strip }); };
    const span = r => (r.contacts.length ? r.contacts[r.contacts.length - 1][1] - r.contacts[0][0] : NaN);
    const bare = VEL.map(v => full(1, v));
    for (const th of THICK) VEL.forEach((v, vi) => {
      const r = full(1, v, { ...STRIP, d: STRIP.d * th });
      k.partials.forEach((_, j) => stripRows[j].push(r2(Math.max(-150, Math.min(40, db(r.amp[j], bare[vi].amp[j]))))));
      contactRow.push(Number(Math.max(-8, Math.min(8, Math.log2(span(r) / span(bare[vi])))).toFixed(3)));
    });
  }
  text = text.slice(0, e1) + `,"voicing":${JSON.stringify(rows)},"voicing_contact":${JSON.stringify(vcontact)}` + (stripRows ? `,"strip":${JSON.stringify(stripRows)},"strip_contact":${JSON.stringify(contactRow)}` : '') + text.slice(e1);
  if (k.midi % 12 === 0) console.error(`key ${k.midi}: strip p1 v9/v16 full ${stripRows ? stripRows[0][13] + '/' + stripRows[0][15] : '-'} contact ${contactRow ? contactRow[13] : '-'}; voicing contact ${vcontact.join('/')}; partial 1 ${rows[0].join('/')}, partial at ~4 kHz ${(rows[k.partials.findIndex(p => p[0] >= 4000)] ?? ['-']).join('/')} dB per octave`);
}
fs.writeFileSync(file, text);
