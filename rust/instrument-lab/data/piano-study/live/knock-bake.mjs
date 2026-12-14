// LIVE.md pass 10, item 4: the knock's own velocity law (knock-law.mjs ->
// knock-law.json) baked into a COPY of the tables, for the engine to read
// once it learns the field (not before: the voice and the tables are on hold
// while night/integration lands).
// Per key, every knock mode and noise band takes the law at its frequency:
//   level(v) - level(v_ref) = s x + q x^2,  x = (L - 9) / 16 = v - 9/16
// (layer L of 16 struck at velocity L / 16), s and q read from the law's
// third-octave bands (linear in log frequency between band centres, held at
// the end bands), each a quadratic in z = (key - 60) / 40. Written into the
// key's knock as "velocity_law": {"modes": [[s, q], ...], "noise": [[s, q], ...]},
// in place of the knock's broadband slope_db and the strings' contact tilt
// (pass 4) when the engine reads it.
// CAVEAT (from knock-law.mjs): the law is measured 20-150 ms after the strike,
// the knock's ring and its noise's tail, not its first milliseconds; it is
// the between-partial sound a listener hears after the strike. The knock's
// first milliseconds (the pulse's front) keep no measured law.
// Prints, per octave key, the growth from layer 5 to layer 16 the law gives
// at the knock's modes (mean) and bands (1, 4, 10 kHz) against the shipped
// broadband slope (slope_db per unit velocity over the same span).
// --modes-only: the law for the knock's modes (the board's ring, what the
// law measured) and none for its noise bands, which keep the broadband slope
// and the contact tilt (the bands start at the strike: the bright front the
// law does not see).
// usage: node knock-bake.mjs <copy of note-grand.json to edit> [--modes-only]
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const LAW = JSON.parse(fs.readFileSync(here + 'knock-law.json')).law;
const file = process.argv[2];
if (!file) throw Error('usage: node knock-bake.mjs <copy of note-grand.json>');
let text = fs.readFileSync(file, 'utf8');
const T = JSON.parse(text);
const centres = Object.keys(LAW).map(Number).sort((a, b) => a - b);
const poly = (c, z) => c[0] + c[1] * z + c[2] * z * z;
// s, q at frequency hz for key midi
function at(midi, hz) {
  const z = (midi - 60) / 40, v = c => [poly(LAW[c].s, z), poly(LAW[c].q, z)];
  if (hz <= centres[0]) return v(centres[0]);
  if (hz >= centres[centres.length - 1]) return v(centres[centres.length - 1]);
  for (let i = 1; i < centres.length; i++) if (hz <= centres[i]) {
    const a = centres[i - 1], b = centres[i], u = Math.log(hz / a) / Math.log(b / a), [sa, qa] = v(a), [sb, qb] = v(b);
    return [sa + u * (sb - sa), qa + u * (qb - qa)];
  }
}
const r2 = x => Number(x.toFixed(2));
const growth = ([s, q], L0, L1) => { const x0 = (L0 - 9) / 16, x1 = (L1 - 9) / 16; return s * (x1 - x0) + q * (x1 * x1 - x0 * x0); };
for (const k of T.keys) {
  if (!k.knock) continue;
  const modes = (k.knock.modes ?? []).map(m => at(k.midi, m[0]).map(r2));
  const noise = process.argv.includes('--modes-only') ? [] : (k.knock.noise ?? []).map(b => at(k.midi, b[0]).map(r2));
  // inserted as text before the knock object's closing brace (the rest of
  // the file byte for byte, as the other bakes keep it)
  const head = `"midi":${k.midi},`, a0 = text.indexOf(head), k0 = text.indexOf('"knock":{', a0);
  if (a0 < 0 || k0 < 0) throw Error('key ' + k.midi + ': no knock in the text');
  let depth = 0, end = -1;
  for (let i = k0 + 8; i < text.length; i++) { const ch = text[i]; if (ch === '{' || ch === '[') depth++; else if (ch === '}' || ch === ']') { depth--; if (depth === 0) { end = i; break; } } }
  if (text.slice(k0, end).includes('"velocity_law"')) throw Error('key ' + k.midi + ' already has a knock velocity law');
  text = text.slice(0, end) + `,"velocity_law":${JSON.stringify({ modes, noise })}` + text.slice(end);
  if (k.midi % 12 === 0) {
    const mean = modes.length ? modes.reduce((a, m) => a + growth(m, 5, 16), 0) / modes.length : NaN;
    const band = hz => growth(at(k.midi, hz), 5, 16).toFixed(1);
    console.log(`key ${k.midi}: layer 5 -> 16, law: modes ${mean.toFixed(1)} dB, bands 1/4/10 kHz ${band(1000)}/${band(4000)}/${band(10000)} dB; shipped broadband ${(k.knock.slope_db * 11 / 16).toFixed(1)} dB (plus the contact tilt)`);
  }
}
fs.writeFileSync(file, text);
