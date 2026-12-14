// LIVE.md pass 10: the knock's velocity law judged in the engine. Per
// sampled key and third-octave band, the between-partial energy 20-150 ms
// after the strike (harm.mjs: `res`), its growth from layer 3 to layer 15,
// engine against the recording (harm-rec16.json), where the recording's band
// stands 10 dB over its floor at both layers; and the band's level at layer
// 11 (re layer 9's whole between-partial energy... here re the same band at
// layer 3 is the growth; the level is re the key's own partial energy at
// layer 11 so the knock sits right against the strings). rms over bands in
// three ranges, Eb keys held out of the law and reported apart.
// usage: node knock-score.mjs <tag> [<tag> ...]   (artifacts/piano-live/p10b/harm-<tag>.json, VOICE renders)
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const A = here + '../../../../../artifacts/piano-live/';
const R = JSON.parse(fs.readFileSync(A + 'p6/harm-rec16.json'));
const CENTRES = [...Array(28)].map((_, i) => 31.25 * 2 ** (i / 3));
const RANGES = [['<1k', 0, 1000], ['1-4k', 1000, 4000], ['>4k', 4000, 1e9]];
const db = x => 10 * Math.log10(x + 1e-30);
const sumE = t => (t.part ?? t.partials ?? []).reduce?.((a, x) => a + (x > 0 ? x : 0), 0);
for (const tag of process.argv.slice(2)) {
  const E = JSON.parse(fs.readFileSync(A + `p10b/harm-${tag}.json`));
  const acc = {}; const add = (grp, key, v) => { const a = (acc[grp + key] ??= { s: 0, n: 0 }); a.s += v * v; a.n++; };
  for (const k of Object.keys(E).map(Number)) {
    const r3 = R[k]?.[3], r15 = R[k]?.[15], e3 = E[k]?.[3], e15 = E[k]?.[15]; if (!(r3 && r15 && e3 && e15)) continue;
    const held = k % 12 === 3 ? 'held' : 'fit';
    CENTRES.forEach((c, b) => { const ok = [r3, r15].every(t => t.res[b] > -200 && t.res[b] - t.resFloor[b] >= 10); if (!ok || !(e3.res[b] > -200 && e15.res[b] > -200)) return;
      const g = (e15.res[b] - e3.res[b]) - (r15.res[b] - r3.res[b]); const rg = RANGES.find(([, a, z]) => c >= a && c < z)[0]; add(held, rg, g); });
  }
  console.log(`${tag}: knock growth layer 3 -> 15, engine minus recording, rms dB: ` + ['fit', 'held'].map(h => `${h} ` + RANGES.map(([n]) => { const a = acc[h + n]; return `${n} ${a ? Math.sqrt(a.s / a.n).toFixed(1) : '-'} (${a?.n ?? 0})`; }).join(', ')).join(' | '));
}
