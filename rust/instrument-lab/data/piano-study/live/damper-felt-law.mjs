// LIVE.md problem 11: the damper felt's rate, fitted on the reference's key-up recordings.
//
// M5's felt law (no recordings then) made each partial's felt rate grow with
// its frequency (sin^2 of the felt's place, times 1 + f / 2 kHz) on top of a
// fundamental's damped T60 anchored at 0.9 s (A0) to 0.15 s (F6). The key-up
// recordings (Salamander harmL, every minor third A0-D#6) say otherwise: after
// the felt lands, a key's partials fall at about one rate whatever their
// frequency (A2: 56-148 dB/s for n = 1-14; the engine 110-680), 50-80 dB/s
// through the bass and middle and 20-50 in the top damped octave. A felt pad
// pressed on a string is a dashpot at a point: a mode loses energy to it as
// its shape's square there, which averages the same for every mode (the
// grown-with-frequency term has no support in the data).
//
// Law: each damped key's felt rate (amplitude, 1/s), the same for every
// partial and body-ring entry, is exp(a + b (midi - 60)) / 8.686 (the measured
// slope in dB/s, as amplitude rate), a and b least squares in log on the A and
// C keys; the D# keys are held out. Only damper.partials and damper.body of
// damped keys change, in place.
// usage: node damper-felt-law.mjs <note-grand.json>        (edits)
//        node damper-felt-law.mjs                          (fit report only)
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
const here = fileURLToPath(new URL('.', import.meta.url));
const data = JSON.parse(fs.readFileSync(here + 'release-stage1.json', 'utf8')).sets.L;
const med = a => { a = a.filter(x => x != null && Number.isFinite(x)).sort((x, y) => x - y); return a[Math.floor((a.length - 1) / 2)]; };
const pts = data.map(k => ({ midi: k.midi, slope: med(k.rows.map(r => r.slope)) }));
const held = m => m % 12 === 3; // D# keys
const fit = pts.filter(p => !held(p.midi));
const n = fit.length, mx = fit.reduce((s, p) => s + p.midi - 60, 0) / n, my = fit.reduce((s, p) => s + Math.log(p.slope), 0) / n;
const b = fit.reduce((s, p) => s + (p.midi - 60 - mx) * (Math.log(p.slope) - my), 0) / fit.reduce((s, p) => s + (p.midi - 60 - mx) ** 2, 0);
const a = my - b * mx;
export const slopeDb = midi => Math.exp(a + b * (midi - 60));
let err = { fit: [], held: [] };
for (const p of pts) {
  const e = 20 * Math.log10(slopeDb(p.midi) / p.slope) / 20 * 100; // percent-ish in log
  (held(p.midi) ? err.held : err.fit).push(Math.abs(Math.log(slopeDb(p.midi) / p.slope)));
  console.error(`${p.midi}${held(p.midi) ? ' (held out)' : ''}: measured ${p.slope} dB/s, law ${slopeDb(p.midi).toFixed(1)}`);
}
const gm = x => (Math.exp(x.reduce((s, v) => s + v, 0) / x.length) - 1) * 100;
console.error(`law: ${Math.exp(a).toFixed(1)} dB/s at C4, x${Math.exp(12 * b).toFixed(3)} per octave; mean |log error| fit ${gm(err.fit).toFixed(0)} %, held out ${gm(err.held).toFixed(0)} %`);

const file = process.argv[2];
if (file) {
  let text = fs.readFileSync(file, 'utf8');
  const t = JSON.parse(text);
  const r = x => Number(x.toFixed(3));
  let edited = 0;
  for (const k of t.keys) {
    if (!k.damper || !k.damper.damped) continue;
    const rate = r(slopeDb(k.midi) / (20 / Math.log(10)));
    const parts = k.damper.partials.map(() => rate), body = k.damper.body.map(() => rate);
    // The key's own damper object: from its "midi" to the next "damper":{...}.
    const at = text.indexOf(`{"midi":${k.midi},`);
    if (at < 0 || text.indexOf(`{"midi":${k.midi},`, at + 1) >= 0) throw Error('key ' + k.midi + ' not found once');
    const d0 = text.indexOf('"damper":{', at), d1 = text.indexOf('}', d0);
    let obj = text.slice(d0, d1 + 1);
    obj = obj.replace(/"partials":\[[^\]]*\]/, `"partials":${JSON.stringify(parts)}`)
      .replace(/"body":\[[^\]]*\]/, `"body":${JSON.stringify(body)}`);
    text = text.slice(0, d0) + obj + text.slice(d1 + 1);
    edited++;
  }
  fs.writeFileSync(file, text);
  console.error(`${edited} damped keys set`);
}
