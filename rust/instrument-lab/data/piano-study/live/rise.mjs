// LIVE.md pass 9, item 1: the attack's rise, strike-aligned.
// Measure (one definition for recording and engine): the envelope is the
// power of both channels in 0.5 ms frames (a 1 ms Hann-weighted average
// hop 0.5 ms). The strike is the first frame within 30 dB of the envelope's
// maximum over the first 300 ms. The rise is the time from the strike to the
// first frame at 50 % (-6 dB) and at 90 % (-0.9 dB) of that maximum; the
// maximum is the first 100 ms's, so a note's later swell (beating) does not
// count. Overall, and in three bands (fourth-order Butterworth-like
// cascades: < 500 Hz, 500-2000 Hz, > 2000 Hz), each band aligned to the
// OVERALL strike, so the bands' order of arrival shows.
// usage: node rise.mjs <wav> [...]    (prints t50/t90 ms overall and per band)
//        import { rise } from './rise.mjs'
import { readWav, biquad } from './wav.mjs';
const FR = 0.0005;
function env(chs, rate, from, len) { const hop = Math.round(FR * rate), win = 2 * hop, n = Math.floor(len / hop), out = new Float64Array(n);
  for (let i = 0; i < n; i++) { let s = 0; for (let j = 0; j < win; j++) { const w = 0.5 - 0.5 * Math.cos(2 * Math.PI * (j + 0.5) / win); for (const c of chs) { const v = c[from + i * hop + j] ?? 0; s += w * v * v; } } out[i] = s; } return out; }
const band = (x, rate, lo, hi) => { let y = x; if (lo) { y = biquad(biquad(y, 'hp', lo, rate), 'hp', lo, rate); } if (hi) { y = biquad(biquad(y, 'lp', hi, rate), 'lp', hi, rate); } return y; };
export function rise(path) {
  const w = readWav(path), chs = w.ch.slice(0, 2), rate = w.rate;
  const e = env(chs, rate, 0, Math.min(chs[0].length, Math.round(0.4 * rate)));
  let mx = 0; for (let i = 0; i < Math.min(e.length, 0.3 / FR); i++) mx = Math.max(mx, e[i]);
  const s = e.findIndex(v => v > mx * 1e-3); // the strike: within 30 dB of the maximum
  const times = en => { const m = Math.max(...en.slice(s, s + Math.round(0.1 / FR))); const t = f => { const i = en.findIndex((v, j) => j >= s && v >= f * m); return i < 0 ? NaN : (i - s) * FR * 1e3; }; return [t(0.5 ** 2), t(0.9 ** 2)]; };
  const out = { all: times(e) };
  for (const [name, lo, hi] of [['low', 0, 500], ['mid', 500, 2000], ['high', 2000, 0]]) {
    const b = chs.map(c => band(c, rate, lo, hi));
    out[name] = times(env(b, rate, 0, e.length * Math.round(FR * rate)));
  }
  return out;
}
if (process.argv[1]?.endsWith('rise.mjs')) for (const p of process.argv.slice(2)) { const r = rise(p); console.log(p.split('/').pop(), Object.entries(r).map(([k, v]) => `${k} ${v[0].toFixed(1)}/${v[1].toFixed(1)}`).join('  ')); }
