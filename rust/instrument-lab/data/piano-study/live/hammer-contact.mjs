// LIVE.md pass 4, problem 8: write the hammer's contact law
// (hammer-contact.json, from hammer-contact-fit.mjs) into the tables.
// Every key's excitation becomes [slope, 0, 1, contact_s, alpha, q]: its
// fitted (recorded) keys their own shrunk values, every other key the
// law's. Each string partial's level at the reference velocity moves so
// that its mean over the recorded layers (v = 3, 7, 11, 15 / 16) where the
// recordings could read it is what the old law gave it: the fitted levels
// stay anchored where the recordings put them, only their change with
// velocity is the new law's. A layer reads a partial when the nearest
// recorded key's third-octave band holding it stands 10 dB over that
// recording's floor (hammer-bands.json, hammer-floors.json): a soft
// layer's top partials were read at the floor, so the old levels are
// trusted there only at the loud layers.
// usage: node hammer-contact.mjs <hammer-contact.json> <note-grand.json>
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
const here = fileURLToPath(new URL('.', import.meta.url));
const fit = JSON.parse(fs.readFileSync(process.argv[2]));
const R = JSON.parse(fs.readFileSync(here + 'hammer-bands.json'));
const FL = JSON.parse(fs.readFileSync(here + 'hammer-floors.json'));
const sampled = Object.keys(R).map(Number);
const near = midi => sampled.reduce((a, b) => (Math.abs(b - midi) < Math.abs(a - midi) ? b : a));
const readable = (midi, hz) => {
  const k = near(midi), b = Math.round(3 * Math.log2(hz / 31.25));
  if (b < 0 || b >= 28) return [false, false, false, true];
  const ok = [3, 7, 11, 15].map(L => R[k][L][b] >= FL[k][L][b] + 10);
  return ok.some(x => x) ? ok : [false, false, false, true];
};
const file = process.argv[3];
let text = fs.readFileSync(file, 'utf8');
const t = JSON.parse(text);
const vref = t.reference_velocity, layers = [3, 7, 11, 15].map(l => l / 16);
const S = (hz, T) => { const x = 2 * Math.PI * hz * T; return -10 * fit.q * Math.log10(1 + x * x); };
const r = (x, d) => Number(x.toFixed(d));
for (const k of t.keys) {
  const p = (k.role === 'fitted' && fit.own[k.midi]) || fit.law[k.midi];
  const [so, bo, po] = k.excitation;
  const mean = (hz, f) => { const ok = readable(k.midi, hz); let a = 0, n = 0; layers.forEach((v, i) => { if (ok[i]) { a += f(v); n++; } }); return a / n; };
  const old = hz => mean(hz, v => so * (v - vref) + bo * (hz / 1000) ** po * Math.log2(v / vref));
  const neu = hz => mean(hz, v => {
    const G = p.slope * (v - vref), T = p.contact_s * 10 ** (-fit.alpha * G / 20);
    return G + S(hz, T) - S(hz, p.contact_s);
  });
  const head = `"midi":${k.midi},"role":"${k.role}"`;
  const at = text.indexOf(head);
  const e0 = text.indexOf('"excitation":[', at), e1 = text.indexOf(']', e0) + 1;
  text = text.slice(0, e0) + `"excitation":[${r(p.slope, 3)},0.0,1.0,${p.contact_s},${fit.alpha},${fit.q}]` + text.slice(e1);
  const p0 = text.indexOf('"partials":', at), p1 = text.indexOf(',"body":', p0);
  let seg = text.slice(p0, p1), count = 0;
  seg = seg.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),((?:\[[^\[\]]*\],?)+)\]/g, (m0, hz, lv, vel, modes) => {
    count++;
    const d = old(+hz) - neu(+hz);
    return `[${hz},${r(+lv + d, 2)},${vel},${modes}]`;
  });
  if (count !== k.partials.length) throw Error('key ' + k.midi);
  text = text.slice(0, p0) + seg + text.slice(p1);
}
fs.writeFileSync(file, text);
