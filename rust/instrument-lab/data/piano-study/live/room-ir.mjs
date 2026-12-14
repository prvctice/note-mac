// LIVE.md pass 9, item 3: the room at rest, measured from the app path.
// The room is the last stage. With the same seeds (one id, chain-variants.mjs)
// the app's output is the attitude's output (dry) times the room's dry gain
// plus the room's wet sound, so wet = app - g * dry. g is fitted on the first
// 8 ms after the strike, before the room's predelay (13 ms at rest) lets
// anything through. From each note (held 1.0 s, then its damper):
//   - decay per octave band, 125 Hz to 8 kHz: the wet sound's level from 0.3
//     to 0.9 s after the key up (the strings damped, the room ringing), slope
//     in dB/s and T60 = 60 / slope;
//   - the wet sound's spectrum against the dry's over the whole note (dB per
//     octave band, re the band's dry level);
//   - direct-to-reverberant: total dry energy over total wet energy.
// usage: node room-ir.mjs <app.wav> <glue.wav> [...pairs]
import { readWav, biquad } from './wav.mjs';
import { strike } from './bands.mjs';
const OCT = [125, 250, 500, 1000, 2000, 4000, 8000];
const band = (x, rate, fc) => { const lo = fc / Math.SQRT2, hi = fc * Math.SQRT2; let y = biquad(biquad(x, 'hp', lo, rate), 'hp', lo, rate); return hi < rate / 2.2 ? biquad(biquad(y, 'lp', hi, rate), 'lp', hi, rate) : y; };
const args = process.argv.slice(2);
for (let a = 0; a < args.length; a += 2) {
  const W = readWav(args[a]), D = readWav(args[a + 1]), r = W.rate, s = strike(D);
  const n = Math.min(W.ch[0].length, D.ch[0].length);
  // g by least squares over strike .. strike + 8 ms (both channels)
  let num = 0, den = 0; for (const c of [0, 1]) for (let i = s; i < s + Math.round(0.008 * r); i++) { num += W.ch[c][i] * D.ch[c][i]; den += D.ch[c][i] ** 2; }
  const g = num / den;
  const wet = [0, 1].map(c => Float64Array.from({ length: n }, (_, i) => W.ch[c][i] - g * D.ch[c][i]));
  const dry = [0, 1].map(c => Float64Array.from({ length: n }, (_, i) => g * D.ch[c][i]));
  const e = (x, t0, t1) => { let s2 = 0; for (const c of x) for (let i = Math.round(t0 * r); i < Math.min(n, Math.round(t1 * r)); i++) s2 += c[i] ** 2; return s2; };
  const db = v => 10 * Math.log10(v + 1e-30);
  const ku = s / r + 1.0; // key up
  const rows = OCT.map(fc => { const wb = wet.map(c => band(c, r, fc)), dbb = dry.map(c => band(c, r, fc));
    const l1 = db(e(wb, ku + 0.3, ku + 0.4)), l2 = db(e(wb, ku + 0.8, ku + 0.9)), slope = (l2 - l1) / 0.5;
    return `${fc} Hz: T60 ${slope < 0 ? (-60 / slope).toFixed(2) : '-'} s, wet re dry ${(db(e(wb, s / r, ku)) - db(e(dbb, s / r, ku))).toFixed(1)} dB`; });
  console.log(`${args[a].split('/').pop()}: dry gain ${g.toFixed(3)}; direct-to-reverberant (the note) ${(db(e(dry, s / r, ku + 1)) - db(e(wet, s / r, ku + 1))).toFixed(1)} dB\n  ` + rows.join('\n  '));
}
