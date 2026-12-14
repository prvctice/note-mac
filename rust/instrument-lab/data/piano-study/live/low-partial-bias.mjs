// LIVE.md problem 4, second part (run after bass-level-bias.mjs): the bass
// law keys' lowest partials are a further 3 dB too quiet.
// BASS.md's radiation law (a high-pass in frequency, corner 89.8 Hz,
// 12.75 dB/oct) gives every unrecorded bass key's partials under ~200 Hz
// their level. It was fitted as a median in dB over points scattering
// +-9 dB key to key (F#1's fundamental 11 dB over the law, A1's 17
// under), so in power it sits under the keys it was fitted on. Measured on
// the tables: partials under 150 Hz, against the same key's partials 4-6,
// the fitted bass keys (C1-A2) sit +2.3 dB (mean in dB) and +3.2 dB (mean
// in power) over their law neighbours. Held-out Eb2 played its 44-89 Hz
// octave 4.2 dB under its recording. Every non-fitted key from A0 to A#2
// takes +3.2 dB on its string partials under 150 Hz, tapering to 0 at 250
// Hz. Only those numbers change, in place.
// usage: node low-partial-bias.mjs <note-grand.json>
import fs from 'node:fs';
const file = process.argv[2];
let text = fs.readFileSync(file, 'utf8');
const t = JSON.parse(text);
const gain = hz => (hz <= 150 ? 3.2 : hz >= 250 ? 0 : 3.2 * (250 - hz) / 100);
for (const k of t.keys) {
  if (k.role === 'fitted' || k.midi > 46) continue;
  const head = `"midi":${k.midi},"role":"${k.role}"`;
  const at = text.indexOf(head);
  if (at < 0 || text.indexOf(head, at + 1) >= 0) throw Error('key ' + k.midi);
  const p0 = text.indexOf('"partials":', at), p1 = text.indexOf(',"body":', p0);
  let seg = text.slice(p0, p1), n = 0, changed = 0;
  seg = seg.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),\[/g, (m0, hz, lv, vel) => {
    n++;
    const g = gain(Number(hz));
    if (g === 0) return m0;
    changed++;
    return `[${hz},${Number((Number(lv) + g).toFixed(4))},${vel},[`;
  });
  if (n !== k.partials.length) throw Error(`key ${k.midi}: ${n} of ${k.partials.length} partials`);
  text = text.slice(0, p0) + seg + text.slice(p1);
  console.log(k.midi, k.role, changed, 'low partials');
}
fs.writeFileSync(file, text);
