// LIVE.md pass 11: each sampled key's LEVEL against its recording (the guards
// judge levels only within a key). Per key: the partials' band energy over
// 0.03-0.1 s, both channels (decay-fit.mjs takeBands at the recording's
// partials; the frame-length factor cancels between render and recording),
// render minus recording, dB; the median over the fitted keys taken off
// (the engine's calibration). The held-out keys' numbers are the law's
// prediction of how loud an unrecorded key is.
// usage: node key-level.mjs <tag> [<tag> ...]   (renders p8/n/<tag>-voice-<k>-9.wav)
import { takeBands } from './decay-fit.mjs';
import { partialsOf } from './harm.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const db = x => 10 * Math.log10(x + 1e-30);
const e0 = b => b.E.reduce((a, E) => { let s = 0, n = 0; b.t.forEach((t, i) => { if (t >= 0.03 && t < 0.1) { s += E[i]; n++; } }); return a + (n ? s / n : 0); }, 0);
const rec = {}; for (let k = 21; k <= 105; k += 3) { const ps = partialsOf(k).filter(p => p.hz < 16000); rec[k] = [ps, db(e0(takeBands(A + `ref16/${nm(k)}v9.wav`, ps)))]; }
for (const tag of process.argv.slice(2)) { const off = {}; for (let k = 21; k <= 105; k += 3) off[k] = db(e0(takeBands(A + `p8/n/${tag}-voice-${k}-9.wav`, rec[k][0]))) - rec[k][1];
  const fk = Object.keys(off).map(Number).filter(k => k % 12 !== 3), hk = Object.keys(off).map(Number).filter(k => k % 12 === 3);
  const med = fk.map(k => off[k]).sort((a, b) => a - b)[fk.length >> 1], rms = ks => Math.sqrt(ks.reduce((a, k) => a + (off[k] - med) ** 2, 0) / ks.length);
  console.log(`${tag}: fitted rms ${rms(fk).toFixed(2)}, held-out rms ${rms(hk).toFixed(2)} dB | held-out ${hk.map(k => `${nm(k)} ${(off[k] - med).toFixed(1)}`).join(' ')} | fitted ${fk.map(k => `${nm(k)} ${(off[k] - med).toFixed(1)}`).join(' ')}`); }
