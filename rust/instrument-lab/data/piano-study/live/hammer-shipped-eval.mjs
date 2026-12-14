// LIVE.md pass 6: pass 4's shipped contact law (each key's contact_s from
// the tables, alpha 1.2, q 3) scored by hammer-fit.mjs's protocol (16
// layers, per-take impulse, offsets and flat levels per partial), on every
// sampled key. usage: node hammer-shipped-eval.mjs
import { fitKey } from './hammer-fit.mjs';
import { SAMPLED, held, keyOf } from './hammer-data.mjs';
let a = [0, 0, 0, 0];
for (const k of SAMPLED) {
  const e = keyOf(k).excitation;
  const r = fitKey(k, 'old', { x: [Math.log(e[3]), e[4], e[5]], fixed: true, rounds: 3 });
  console.log(`${held(k) ? 'H' : ' '} ${k}: all fitted layers ${r.fit.rms.toFixed(2)} dB; held layers >2k ${r.heldLayers.rms.toFixed(2)}`);
  if (held(k)) { a[0] += r.fit.rms ** 2 * r.fit.n; a[1] += r.fit.n; a[2] += r.heldLayers.rms ** 2 * r.heldLayers.n; a[3] += r.heldLayers.n; }
}
console.log(`held-out keys pooled: ${Math.sqrt(a[0] / a[1]).toFixed(2)} dB; held layers >2k ${Math.sqrt(a[2] / a[3]).toFixed(2)} dB`);
