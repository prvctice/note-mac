// LIVE.md 13 (the room): a reverb block's impulse response measured.
// usage: node room-measure.mjs <label> <wet.f32> <mix.f32>   (room-ir-params output)
// Prints one JSON line:
//   t60: per octave 63 Hz-8 kHz, Schroeder backward integral, -5 to -25 dB times 3 (s);
//   tail: per octave, the wet's energy re a flat direct sound in that band (dB);
//   dr: direct (first 2 ms of the mixed response) over the rest, dB;
//   early: the wet's first 80 ms energy re its whole energy (dB);
//   colour: the first 80 ms's magnitude spectrum, 125 Hz-4 kHz, std dev (dB)
//     about its own 1/3-octave smoothing (comb colour; a flat diffuse onset ~5.6);
//   ned: normalised echo density (Abel and Huang) of the wet, 20 ms windows, mean over
//     20-80 ms and the time it first reaches 0.9;
//   ring: in the wet's late tail (0.15-0.65 s after its peak), FFT 2^15, the count of
//     bins 100 Hz-6 kHz more than 18 dB over the median of their 1/6 octave, and the
//     largest such excess (a metallic tail rings as narrow peaks; noise rarely passes 15).
import fs from 'node:fs';
import { biquad } from './wav.mjs';
const rate = 48000;
const read = p => { const b = fs.readFileSync(p), n = b.length / 8, L = new Float64Array(n), R = new Float64Array(n); for (let i = 0; i < n; i++) { L[i] = b.readFloatLE(8 * i); R[i] = b.readFloatLE(8 * i + 4); } return [L, R]; };
const [label, wp, mp] = process.argv.slice(2); const wet = read(wp), mix = read(mp);
const db = v => 10 * Math.log10(v + 1e-30);
const band = (x, fc) => { const lo = fc / Math.SQRT2, hi = fc * Math.SQRT2; let y = biquad(biquad(x, 'hp', lo, rate), 'hp', lo, rate); return hi < rate / 2.2 ? biquad(biquad(y, 'lp', hi, rate), 'lp', hi, rate) : y; };
const OCT = [63, 125, 250, 500, 1000, 2000, 4000, 8000];
const t60 = {}, tail = {};
for (const fc of OCT) {
  const b = wet.map(c => band(c, fc)), n = b[0].length, e = new Float64Array(n);
  let acc = 0; for (let i = n - 1; i >= 0; i--) { acc += b[0][i] ** 2 + b[1][i] ** 2; e[i] = acc; }
  const t = lvl => e.findIndex(v => db(v) - db(e[0]) <= lvl) / rate;
  t60[fc] = +(3 * (t(-25) - t(-5))).toFixed(2);
  tail[fc] = +(db(e[0]) - db(2 * (fc * Math.SQRT2 - fc / Math.SQRT2) * 2 / rate)).toFixed(1);
}
const n2 = Math.round(0.002 * rate); let d = 0, r = 0; for (const c of mix) c.forEach((v, i) => (i < n2 ? (d += v * v) : (r += v * v)));
let all = 0, first = 0; const n80 = Math.round(0.08 * rate); for (const c of wet) c.forEach((v, i) => { all += v * v; if (i < n80) first += v * v; });
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; } }
  for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let j = 0; j < l / 2; j++) { const ur = re[i + j], ui = im[i + j], vr = re[i + j + l / 2] * cr - im[i + j + l / 2] * ci, vi = re[i + j + l / 2] * ci + im[i + j + l / 2] * cr; re[i + j] = ur + vr; im[i + j] = ui + vi; re[i + j + l / 2] = ur - vr; im[i + j + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
const spec = (a, len, N) => { const p = new Float64Array(N / 2); for (const c of wet) { const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < len; i++) re[i] = (c[a + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / len)); fft(re, im); for (let k = 0; k < N / 2; k++) p[k] += re[k] ** 2 + im[k] ** 2; } return p; };
// colour of the first 80 ms
let peak = 0, pk = 0; for (let i = 0; i < wet[0].length; i++) { const v = wet[0][i] ** 2 + wet[1][i] ** 2; if (v > peak) { peak = v; pk = i; } }
const on = wet[0].findIndex((v, i) => v * v + wet[1][i] ** 2 > peak * 1e-4);
{ /* colour */ }
const S = spec(on, n80, 16384), hz = k => k * rate / 16384;
const dev = []; for (let k = 1; k < S.length; k++) { const f = hz(k); if (f < 125 || f > 4000) continue; let s = 0, m = 0; for (let j = Math.round(k / 2 ** (1 / 6)); j <= Math.round(k * 2 ** (1 / 6)); j++) { s += S[j]; m++; } dev.push(db(S[k]) - db(s / m)); }
const mean = dev.reduce((a, b) => a + b, 0) / dev.length, colour = Math.sqrt(dev.reduce((a, b) => a + (b - mean) ** 2, 0) / dev.length);
// echo density (left channel)
const x = wet[0], W = Math.round(0.02 * rate), ned = [];
for (let c = on + W / 2; c < on + Math.round(0.3 * rate); c += Math.round(0.002 * rate)) { let s2 = 0; for (let i = c - W / 2; i < c + W / 2; i++) s2 += x[i] ** 2; const sd = Math.sqrt(s2 / W); let out = 0; for (let i = c - W / 2; i < c + W / 2; i++) if (Math.abs(x[i]) > sd) out++; ned.push([(c - on) / rate, out / W / 0.3173]); }
const nedMean = ned.filter(([t]) => t >= 0.02 && t <= 0.08).reduce((a, [, v], _, arr) => a + v / arr.length, 0);
const t90 = (ned.find(([, v]) => v >= 0.9) ?? [NaN])[0];
// ringing in the late tail
const L = spec(pk + Math.round(0.15 * rate), Math.round(0.5 * rate), 32768), hz2 = k => k * rate / 32768;
let count = 0, worst = 0; for (let k = 1; k < L.length; k++) { const f = hz2(k); if (f < 100 || f > 6000) continue; const nb = []; for (let j = Math.round(k / 2 ** (1 / 12)); j <= Math.round(k * 2 ** (1 / 12)); j++) nb.push(L[j]); nb.sort((a, b) => a - b); const ex = db(L[k]) - db(nb[nb.length >> 1]); if (ex > 18 && L[k] >= L[k - 1] && L[k] >= L[k + 1]) count++; worst = Math.max(worst, ex); }
console.log(JSON.stringify({ label, t60, tail, dr: +(db(d) - db(r)).toFixed(1), early: +(db(first) - db(all)).toFixed(1), colour: +colour.toFixed(1), ned: +nedMean.toFixed(2), ned90_s: t90, ring: count, ring_max: +worst.toFixed(1) }));
