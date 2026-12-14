// LIVE.md pass 11 (the owner's "muffled should feel pretty muffled on the
// most extreme"): the felt strip re-baked on the tables as they are now,
// voicing kept. The same simulation as voicing-bake.mjs --strip (hammer-sim's
// series layer: Stulov's hammer on the key's own string, the strip E, q,
// thickness d, unloading exponent ratio hyst; struck at the fitted speeds of
// layers 5, 9, 13, 16; each partial's change against the bare hammer at the
// same speed, dB; the contact's lengthening, octaves), at THICK fractions of
// the full thickness d, written over each key's "strip" and "strip_contact"
// in place (text surgery; nothing else in the file moves).
// --probe=<mm,mm,...> --keys=<k,k,...>: instead, the strip's change at those
// thicknesses for those keys, to judge how well the voice's read (linear
// in thickness from no strip through the nodes) follows the simulation
// between nodes. Writes JSON to stdout.
// usage: node strip-bake.mjs <tables in> <tables out> --strip=E,q,d,hyst
//        node strip-bake.mjs <tables in> - --strip=E,q,d,hyst --probe=0.0625,0.125 --keys=48,60
import fs from 'node:fs';
import { simulate, stringOf, unisonOf } from './hammer-sim.mjs';
import { stulovOf, unpackS } from './hammer-fit.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const LS = JSON.parse(fs.readFileSync(here + 'hammer-law-stulov.json'));
const [inF, outF] = process.argv.slice(2);
const arg = n => process.argv.find(a => a.startsWith(`--${n}=`))?.slice(n.length + 3);
const [E, q, d, hyst] = arg('strip').split(',').map(Number);
const STRIP = { E: E * 1e6, q, d: d * 1e-3, A: 1e-4, alpha: 2.4e-4, hyst: hyst ?? 1 };
const THICK = (arg('thick') ?? '0.25,0.5,0.75,1').split(',').map(Number), VEL = [4, 8, 12, 15].map(i => Math.exp(LS.speeds[i]));
const PROBE = arg('probe')?.split(',').map(Number), KEYS = arg('keys')?.split(',').map(Number);
let text = fs.readFileSync(inF, 'utf8'); const t = JSON.parse(text);
const r2 = x => Number(x.toFixed(2)), db = (a, b) => 20 * Math.log10((a + 1e-30) / (b + 1e-30));
const span = r => (r.contacts.length ? r.contacts[r.contacts.length - 1][1] - r.contacts[0][0] : NaN);
const probe = {};
for (const k of t.keys) { if (KEYS && !KEYS.includes(k.midi)) continue; if (!k.strip || !k.strip.length) continue;
  const np = k.partials.length, N = Math.min(140, Math.ceil(np * 1.4) + 8);
  const c = stulovOf(k.midi), s = stringOf(k, N), u = unisonOf(k.midi, s.f0);
  const full = (v0, strip) => { const th = unpackS([c[0], c[1], c[2], Math.log(1e-6)], k.midi); return simulate({ f: s.f, t60: s.t60, Ms: u.Ms, x0: th.x0, mH: th.m, K: th.K, p: th.p, v0, dt: 4e-7, keepForce: false, account: false, strip }); };
  const bare = VEL.map(v => full(v));
  if (PROBE) { probe[k.midi] = PROBE.map(mm => VEL.map((v, vi) => { const r = full(v, { ...STRIP, d: mm * 1e-3 }); return k.partials.map((_, j) => r2(Math.max(-150, Math.min(40, db(r.amp[j], bare[vi].amp[j]))))); })); continue; }
  const rows = k.partials.map(() => []), cont = [];
  for (const th of THICK) VEL.forEach((v, vi) => { const r = full(v, { ...STRIP, d: STRIP.d * th });
    k.partials.forEach((_, j) => rows[j].push(r2(Math.max(-150, Math.min(40, db(r.amp[j], bare[vi].amp[j]))))));
    cont.push(Number(Math.max(-8, Math.min(8, Math.log2(span(r) / span(bare[vi])))).toFixed(3))); });
  // text surgery: this key's "strip":[...] and "strip_contact":[...]
  const a0 = text.indexOf(`"midi":${k.midi},`), put = (name, val) => { const i0 = text.indexOf(`"${name}":[`, a0) + name.length + 3; let pos = i0, depth = 0; do { const ch = text[pos]; if (ch === '[') depth++; else if (ch === ']') depth--; pos++; } while (depth > 0); text = text.slice(0, i0) + JSON.stringify(val) + text.slice(pos); };
  put('strip', rows); put('strip_contact', cont);
  if (k.midi % 12 === 0) console.error(`key ${k.midi}: partial 1 full strip v9/v16 ${rows[0][13]}/${rows[0][15]} dB, contact ${cont[13]} oct`);
}
if (PROBE) console.log(JSON.stringify(probe));
else { const T2 = JSON.parse(text); if (T2.keys.length !== t.keys.length) throw Error('surgery broke the file'); fs.writeFileSync(outF, text); }
