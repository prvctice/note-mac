// LIVE.md pass 9, item 1: rise.mjs over every sampled key, recording against
// a set of engine renders (artifacts/piano-live/p8/n/<tag>-<point>-<key>-<layer>.wav).
// usage: node rise-map.mjs [tag] [point] [layers]
import { rise } from './rise.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const [tag = 'ship', point = 'voice', layers = '3,11,15'] = process.argv.slice(2);
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const med = a => { const s = a.filter(x => !isNaN(x)).sort((x, y) => x - y); return s[s.length >> 1]; };
for (const L of layers.split(',').map(Number)) {
  const d = { all50: [], all90: [], high50: [], low50: [] }; const line = [];
  for (let k = 21; k <= 105; k += 3) { const nm = names[k % 12] + (Math.floor(k / 12) - 1);
    const r = rise(A + `ref16/${nm}v${L}.wav`), e = rise(A + `p8/n/${tag}-${point}-${k}-${L}.wav`);
    d.all50.push(e.all[0] - r.all[0]); d.all90.push(e.all[1] - r.all[1]); d.high50.push(e.high[0] - r.high[0]); d.low50.push(e.low[0] - r.low[0]);
    line.push(`${nm} ${r.all[0].toFixed(1)}->${e.all[0].toFixed(1)} hi ${r.high[0].toFixed(1)}->${e.high[0].toFixed(1)}`); }
  console.log(`layer ${L}, ${point}: t50 overall recording->engine ms, and the >2 kHz band's t50\n  ` + line.join('\n  '));
  console.log(`  median engine - recording: overall t50 ${med(d.all50).toFixed(1)} ms, t90 ${med(d.all90).toFixed(1)}; >2 kHz t50 ${med(d.high50).toFixed(1)}; <500 Hz t50 ${med(d.low50).toFixed(1)}`);
}
