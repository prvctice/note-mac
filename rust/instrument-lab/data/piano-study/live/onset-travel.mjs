// LIVE.md pass 9, item 1: the strings' start at the wave's travel time.
// For every key without an arrival law (C3 up), pass 1's onset law set the
// strings' start delay_s to a straight-line fit of the law keys' fitted
// delays: 4.4 ms at C3 falling to 1.5 ms at C8. The physics: the strings'
// sound reaches the board when the hammer's wave reaches the bridge, the
// strike point's distance from the bridge over the wave speed,
// (1 - x0) L / (2 L f0) = (1 - x0) / (2 f0): 3.4 ms at C3, 0.84 at C5, 0.21 at
// C7 (x0 from hammer-comb.mjs's law). The tables' delays run 2-2.5 ms long in
// the treble, which is the >2 kHz band's measured lag (rise.mjs). This edits
// only delay_s, and keeps pass 1's rise (rise_s, the fundamental's 8 ms).
// usage: node onset-travel.mjs <note-grand.json>   (edits it in place)
import fs from 'node:fs';
import { x0Law } from './hammer-fit.mjs';
const file = process.argv[2]; let text = fs.readFileSync(file, 'utf8'); const t = JSON.parse(text);
for (const k of t.keys) {
  if (k.arrival) continue;
  const d = (1 - x0Law(k.midi)) / (2 * k.partials[0][0]);
  const head = `"midi":${k.midi},"role":"${k.role}"`, at = text.indexOf(head);
  const i0 = text.indexOf('"delay_s":', at), i1 = text.indexOf(',', i0);
  text = text.slice(0, i0) + `"delay_s":${d.toFixed(6)}` + text.slice(i1);
}
fs.writeFileSync(file, text);
