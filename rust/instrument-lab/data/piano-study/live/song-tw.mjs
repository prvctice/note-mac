// LIVE.md pass 11: twang and weight exactly as LIVE.md defines them (section
// "Twang: the one definition") from song-bands.mjs chords output.
// usage: node song-bands.mjs chords ... > out.txt; node song-tw.mjs out.txt
import fs from 'node:fs';
const L = fs.readFileSync(process.argv[2], 'utf8').split('\n'); let who = null; const out = [];
const m = x => x.reduce((a, b) => a + b, 0) / x.length;
for (const l of L) { if (/engine minus reference/.test(l)) { who = l.split(':')[0].split('/').pop(); out.push({ who, w: {} }); continue; }
  const r = l.match(/^\s+(\d+)-(\d+)\s+ms \(\s*\d+ chords\):\s+(.*)$/); if (r && who) out[out.length - 1].w[r[1]] = r[3].trim().split(/\s+/).map(Number); }
for (const o of out) { const w = o.w, hi = k => m(w[k].slice(4, 7)), wt = k => m(w[k].slice(0, 2)) - m(w[k].slice(2, 4));
  console.log(`${o.who.padEnd(18)} twang ${(hi('500') - (hi('0') + hi('30')) / 2).toFixed(2)}; weight ${['0', '30', '150', '500'].map(k => wt(k).toFixed(2)).join(' / ')}`); }
