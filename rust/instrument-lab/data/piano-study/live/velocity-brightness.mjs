// LIVE.md pass 3, problem 8: the hammer's brightness with velocity is too
// weak. A harder strike's shorter felt contact reaches higher partials; the
// recordings' energy above 2 kHz (re below, first 120 ms) grows by 19-38 dB
// from layer 3 to 15 over A0-C6 where the engine's grew by 4-28. The
// tables' excitation brightness `bright_db` (in dB per octave of velocity
// at 1 kHz, times (f/1k)^power; zero at the reference velocity, so the
// sound at the reference velocity is unchanged) is scaled per key by
// velocity-brightness.json: { key: factor } for the fitted keys up to A6
// (fitted by velocity-brightness-fit.sh on layers 3 and 15), the curve
// through them for every other key (log-linear between neighbours, flat
// past the ends; above A6 the measure mixes in fundamentals, so 1).
// usage: node velocity-brightness.mjs <factors.json> <note-grand.json>
import fs from 'node:fs';
const fac = JSON.parse(fs.readFileSync(process.argv[2]));
const file = process.argv[3];
let text = fs.readFileSync(file, 'utf8');
const t = JSON.parse(text);
const ks = Object.keys(fac).map(Number).sort((a, b) => a - b);
const at = key => {
  if (!ks.length || key > 93) return 1;
  if (key <= ks[0]) return fac[ks[0]];
  if (key >= ks.at(-1)) return fac[ks.at(-1)];
  let i = 0;
  while (ks[i + 1] < key) i++;
  const [a, b] = [ks[i], ks[i + 1]], w = (key - a) / (b - a);
  return Math.exp(Math.log(fac[a]) * (1 - w) + Math.log(fac[b]) * w);
};
for (const k of t.keys) {
  const f = at(k.midi);
  if (f === 1) continue;
  const head = `"midi":${k.midi},"role":"${k.role}"`;
  const i0 = text.indexOf('"excitation":[', text.indexOf(head));
  const i1 = text.indexOf(']', i0);
  const [s, b, p] = JSON.parse(text.slice(i0 + 13, i1 + 1));
  text = text.slice(0, i0) + `"excitation":[${s},${Number((b * f).toFixed(4))},${p}]` + text.slice(i1 + 1);
}
fs.writeFileSync(file, text);
