// LIVE.md pass 9, item 3: the rest room's impulse response (rust/dsp example
// room-ir: one unit sample through the reverb block at the rest's values).
// Per octave band 125 Hz-8 kHz: T60 from the Schroeder backward integral
// (-5 to -25 dB, times 3), and the tail's energy re a flat direct sound
// (the input impulse is flat). Direct-to-reverberant at the rest's mix:
// the first 2 ms's energy over the rest.
// usage: node room-ir-analyse.mjs <wet.f32> <mix.f32>
import fs from 'node:fs';
import { biquad } from './wav.mjs';
const rate = 48000;
const read = p => { const b = fs.readFileSync(p), n = b.length / 8, L = new Float64Array(n), R = new Float64Array(n); for (let i = 0; i < n; i++) { L[i] = b.readFloatLE(8 * i); R[i] = b.readFloatLE(8 * i + 4); } return [L, R]; };
const [wet, mix] = process.argv.slice(2).map(read);
const band = (x, fc) => { const lo = fc / Math.SQRT2, hi = fc * Math.SQRT2; let y = biquad(biquad(x, 'hp', lo, rate), 'hp', lo, rate); return biquad(biquad(y, 'lp', hi, rate), 'lp', hi, rate); };
const db = v => 10 * Math.log10(v + 1e-30);
const rows = [];
for (const fc of [125, 250, 500, 1000, 2000, 4000, 8000]) {
  const b = wet.map(c => band(c, fc)), n = b[0].length, e = new Float64Array(n);
  let acc = 0; for (let i = n - 1; i >= 0; i--) { acc += b[0][i] ** 2 + b[1][i] ** 2; e[i] = acc; }
  const t = lvl => e.findIndex(v => db(v) - db(e[0]) <= lvl) / rate;
  rows.push(`${String(fc).padStart(5)} Hz: T60 ${(3 * (t(-25) - t(-5))).toFixed(2)} s, tail energy ${(db(e[0]) - db(2 * Math.SQRT2 * fc / Math.SQRT2 * 2 / rate)).toFixed(1)} dB re a flat direct sound in the band`);
}
const n2 = Math.round(0.002 * rate); let d = 0, r = 0; for (const c of mix) c.forEach((v, i) => (i < n2 ? (d += v * v) : (r += v * v)));
console.log(rows.join('\n') + `\ndirect-to-reverberant at the rest's mix: ${(db(d) - db(r)).toFixed(1)} dB`);
