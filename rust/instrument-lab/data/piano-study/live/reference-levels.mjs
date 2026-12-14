// LIVE.md pass 9, item 2: the fitted keys' partial levels at the reference
// velocity, taken from the reference layer itself.
// The cause found: the tables' levels at the reference velocity (9/16) were
// never measured. The 4-layer bake (layers 3, 7, 11, 15) evaluated them
// through its excitation law, fitted unweighted on every partial (the
// untracked ones inferred near the soft layers' floor, LIVE.md pass 4).
// Pass 4 then kept each partial's mean over the readable layers of that law,
// so the law's error stayed. With all 16 layers on disk, layer 9 IS the
// reference velocity. For each fitted key from C2 to C7 (below C2 the
// partials are closer than the estimator resolves; above C7 there are two
// or three partials and the top's estimator problem, LIVE.md problem 7):
// each readable partial's level re the fundamental, voice alone against its
// own recording (partial-guard.mjs, the same estimator on both), and the
// table's level moved by the difference (at most +-12 dB).
// Keys between fitted keys (law keys, held-out keys included) take the
// correction interpolated linearly in key between their two fitted
// neighbours, at the same frequency (each neighbour's corrections
// interpolated in log frequency, 0 outside the readable range).
// --fitted-only leaves every other key as it was (the held-out keys say the
// interpolation does not carry: their errors are their own, see LIVE.md).
// usage: node reference-levels.mjs <tag of the voice renders at layer 9> <note-grand.json to edit> [--fitted-only]
import fs from 'node:fs';
import { partialsAt, compareKey } from './partial-guard.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const [tag, file] = process.argv.slice(2);
let text = fs.readFileSync(file, 'utf8'); const t = JSON.parse(text);
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const corr = {}; // fitted key -> [[hz, dB]] sorted
for (const k of t.keys.filter(k => k.role === 'fitted' && k.midi >= 36 && k.midi <= 96 && (k.midi - 21) % 3 === 0)) {
  const nm = names[k.midi % 12] + (Math.floor(k.midi / 12) - 1);
  const c = compareKey(partialsAt(A + `ref16/${nm}v9.wav`, k.midi), partialsAt(A + `p8/n/${tag}-voice-${k.midi}-9.wav`, k.midi));
  corr[k.midi] = c.rows.map(r => [r.hz, Math.max(-12, Math.min(12, -r.dl))]).sort((a, b) => a[0] - b[0]);
}
const at = (pts, hz) => { if (!pts || !pts.length || hz < pts[0][0] || hz > pts[pts.length - 1][0]) return 0; for (let i = 1; i < pts.length; i++) if (hz <= pts[i][0]) { const [f0, a] = pts[i - 1], [f1, b] = pts[i]; const u = Math.log(hz / f0) / Math.log(f1 / f0); return a + u * (b - a); } return 0; };
const fitted = Object.keys(corr).map(Number).sort((a, b) => a - b);
const r2 = x => Number(x.toFixed(2));
let moved = 0;
for (const k of t.keys) {
  let f;
  if (corr[k.midi]) { const own = new Map(corr[k.midi].map(([hz, d]) => [hz.toFixed(1), d])); f = (hz, j) => { const m = corr[k.midi].find(([h]) => Math.abs(h - hz) < 3); return m ? m[1] : 0; }; }
  else if (process.argv.includes('--fitted-only')) continue;
  else { const lo = [...fitted].reverse().find(m => m < k.midi), hi = fitted.find(m => m > k.midi); if (lo === undefined || hi === undefined) continue; const u = (k.midi - lo) / (hi - lo); f = hz => (1 - u) * at(corr[lo], hz) + u * at(corr[hi], hz); }
  const head = `"midi":${k.midi},"role":"${k.role}"`, at0 = text.indexOf(head);
  const p0 = text.indexOf('"partials":', at0), p1 = text.indexOf(',"body":', p0);
  let seg = text.slice(p0, p1), j = 0;
  seg = seg.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),((?:\[[^\[\]]*\],?)+)\]/g, (m0, hz, lv, vel, modes) => { const d = j++ === 0 ? 0 : f(+hz, j); if (d) moved++; return `[${hz},${r2(+lv + d)},${vel},${modes}]`; });
  text = text.slice(0, p0) + seg + text.slice(p1);
}
fs.writeFileSync(file, text);
console.log(`moved ${moved} partial levels; fitted keys corrected: ${fitted.join(' ')}`);
