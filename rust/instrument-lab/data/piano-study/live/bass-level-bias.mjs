// LIVE.md problem 4: the bass law keys are 3 dB too quiet.
// The whole-keyboard level laws are fitted in dB; with this piano's large
// key-to-key and partial-to-partial scatter, a mean in dB sits under the
// mean in power (Jensen), so every key the laws fill is quieter than the
// recorded keys around it. In the bass (A0-Gb2) the five fitted keys sit
// 1.9-4.5 dB (mean 3.1) over the mean of their two law neighbours in total
// string energy, and the held-out recordings agree: at layer 11, Eb1 and
// Eb2 played 5.1 and 3.8 dB under their recordings against 1.2-2.2 for the
// fitted keys around them. From A2 up the fitted keys scatter both ways
// round their neighbours (mean ~0), so the bias is a bass effect.
// Every non-fitted key from A0 to Gb2 takes +3.1 dB on every string
// partial's level (the spectrum's shape, decays and phases unchanged),
// tapering to 0 at Bb2. Only those numbers change, in place.
// usage: node bass-level-bias.mjs <note-grand.json>
import fs from 'node:fs';
const file = process.argv[2];
let text = fs.readFileSync(file, 'utf8');
const t = JSON.parse(text);
const bias = m => (m <= 42 ? 3.1 : m >= 46 ? 0 : 3.1 * (46 - m) / 4);
for (const k of t.keys) {
  const b = bias(k.midi);
  if (k.role === 'fitted' || b === 0) continue;
  const head = `"midi":${k.midi},"role":"${k.role}"`;
  const at = text.indexOf(head);
  if (at < 0 || text.indexOf(head, at + 1) >= 0) throw Error('key ' + k.midi);
  const p0 = text.indexOf('"partials":', at), p1 = text.indexOf(',"body":', p0);
  let seg = text.slice(p0, p1), n = 0;
  seg = seg.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),\[/g, (m0, hz, lv, vel) => {
    n++;
    return `[${hz},${Number((Number(lv) + b).toFixed(4))},${vel},[`;
  });
  if (n !== k.partials.length) throw Error(`key ${k.midi}: ${n} of ${k.partials.length} partials`);
  text = text.slice(0, p0) + seg + text.slice(p1);
  console.log(k.midi, k.role, '+' + b.toFixed(2), 'dB on', n, 'partials');
}
fs.writeFileSync(file, text);
