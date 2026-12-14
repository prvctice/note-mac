// LIVE.md pass 8: evenness.mjs's renders measured in another window
// (default 0-60 ms: the attack, where pass 7's strike table read C5 3.5-5 dB
// quiet), engine minus recording, keyboard median out.
// usage: node evenness-window.mjs [tag] [t0] [t1] [point]
import { measure } from './evenness.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const [tag = 'ship', t0 = '0', t1 = '0.06', point = 'voice'] = process.argv.slice(2);
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const med = a => { const s = [...a].sort((x, y) => x - y); return s[s.length >> 1]; };
for (const L of [3, 11, 15]) {
  const rows = [...Array(29)].map((_, i) => 21 + 3 * i).map(k => { const nm = names[k % 12] + (Math.floor(k / 12) - 1); const r = measure(A + `ref16/${nm}v${L}.wav`, +t0, +t1), e = measure(A + `p8/n/${tag}-${point}-${k}-${L}.wav`, +t0, +t1); return { nm, d: e.level - r.level, b: e.bands.map((x, i) => x - r.bands[i]) }; });
  const m = med(rows.map(r => r.d));
  console.log(`layer ${L} ${point} ${t0}-${t1} s (median ${m.toFixed(1)} out): ` + rows.map(r => `${r.nm} ${(r.d - m).toFixed(1)}`).join('  '));
}
