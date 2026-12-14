// LIVE.md pass 11, third part: a judge of the strike's first 30 ms, which the
// guards (from 30 ms on) do not see. Per sampled key, render and recording
// both strike-aligned (bands.mjs strike), each octave band 63 Hz-8 kHz (the
// song's bands: song-bands.mjs's filters, both channels):
//   O_b = band energy over 0-30 ms against the same band over 30-100 ms, dB
// (the onset: how much stronger the strike's first 30 ms are than what
// follows; knock and strings together, as the ear and the weight index get
// them). Per key: d_b = O_b(render) - O_b(recording), over the bands from the
// key's fundamental's octave up, weighted by the recording's 30-100 ms
// energy share; reported as the weighted mean (signed: + the render's
// strike too strong) and rms. Also the weight of the onset, the mean of the
// 63/125 bands' d minus the 250/500 bands' (the song's weight index, per
// key, in its first window, re the 30-100 ms that follows).
// usage: [POINT=voice LAYER=9] node onset-judge.mjs <tag> [<tag> ...]   (p8/n/<tag>-<POINT>-<k>-<LAYER>.wav against ref16 layer LAYER)
//        node onset-judge.mjs --file <wav> <midi>  (one file's O_b)
import fs from 'node:fs';
import { readWav, biquad } from './wav.mjs';
import { strike } from './bands.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
export const OCT = [63, 125, 250, 500, 1000, 2000, 4000, 8000];
const db = x => 10 * Math.log10(x + 1e-30);
const bandSig = (x, rate, fc) => { const lo = fc / Math.SQRT2, hi = fc * Math.SQRT2; const y = biquad(biquad(x, 'hp', lo, rate), 'hp', lo, rate); return hi < rate / 2.2 ? biquad(biquad(y, 'lp', hi, rate), 'lp', hi, rate) : y; };
const cache = new Map();
export function onset(path) { if (cache.has(path)) return cache.get(path);
  const w = readWav(path), on = strike(w), r = w.rate;
  // the filters ring in from the file's start: run them from 50 ms before the strike
  const a0 = Math.max(0, on - Math.round(0.05 * r)), seg = c => c.subarray(a0, on + Math.round(0.2 * r)), off = on - a0;
  const out = OCT.map(fc => { let e0 = 0, e1 = 0; for (const c of w.ch.slice(0, 2)) { const y = bandSig(seg(c), r, fc); for (let i = off; i < off + Math.round(0.03 * r); i++) e0 += y[i] * y[i]; for (let i = off + Math.round(0.03 * r); i < off + Math.round(0.1 * r); i++) e1 += y[i] * y[i]; }
    return { fc, e0: e0 / 0.03, e1: e1 / 0.07 }; });
  cache.set(path, out); return out; }
export function keyOnset(k, recPath, engPath) {
  const f0 = 27.5 * 2 ** ((k - 21) / 12), R = onset(recPath), E = onset(engPath);
  const use = OCT.map((fc, i) => fc * Math.SQRT2 >= f0);
  const tot = R.reduce((a, b, i) => a + (use[i] ? b.e1 : 0), 0);
  let s = 0, s2 = 0, w = 0; const d = OCT.map((_, i) => (db(E[i].e0) - db(E[i].e1)) - (db(R[i].e0) - db(R[i].e1)));
  OCT.forEach((_, i) => { if (!use[i]) return; const wt = R[i].e1 / tot; s += wt * d[i]; s2 += wt * d[i] * d[i]; w += wt; });
  const wtIdx = (use[0] || use[1]) ? ((d[0] * use[0] + d[1] * use[1]) / (use[0] + use[1]) - (d[2] + d[3]) / 2) : NaN;
  return { mean: s / w, rms: Math.sqrt(s2 / w), d, weight: wtIdx, recO: R.map(b => db(b.e0) - db(b.e1)) };
}
if (process.argv[1]?.endsWith('onset-judge.mjs')) {
  if (process.argv[2] === '--file') { const o = onset(process.argv[3]); console.log(o.map(b => `${b.fc}:${(db(b.e0) - db(b.e1)).toFixed(1)}`).join(' ')); }
  else for (const tag of process.argv.slice(2)) { const res = {};
    const PT = process.env.POINT ?? 'voice', LY = process.env.LAYER ?? 9;
    for (let k = 21; k <= 105; k += 3) res[k] = keyOnset(k, A + `ref16/${nm(k)}v${LY}.wav`, A + `p8/n/${tag}-${PT}-${k}-${LY}.wav`);
    const grp = sel => { const ks = Object.keys(res).map(Number).filter(sel); const m = f => ks.map(k => res[k][f]).filter(isFinite); const mean = a => a.reduce((x, y) => x + y, 0) / a.length; return `mean ${mean(m('mean')).toFixed(2)}, rms ${Math.sqrt(mean(m('rms').map(x => x * x))).toFixed(2)}, onset weight ${mean(m('weight')).toFixed(2)} (${m('weight').length} keys)`; };
    console.log(`${tag}: fitted ${grp(k => k % 12 !== 3)} | held-out ${grp(k => k % 12 === 3)}`);
    if (process.env.BANDS) console.log(Object.entries(res).filter(([k]) => +k >= 33 && +k <= 72).map(([k, r]) => `${nm(+k)} [${r.d.slice(0, 4).map(x => x.toFixed(1)).join(' ')}]`).join(' '));
    if (process.env.KEYS) console.log(Object.entries(res).map(([k, r]) => `${nm(+k)} ${r.mean.toFixed(1)}/${r.rms.toFixed(1)}`).join(' ')); }
}
