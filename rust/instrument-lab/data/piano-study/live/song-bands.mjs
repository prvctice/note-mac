// LIVE.md pass 10: the owner's song (light, twangy) measured.
//   balance <wav> ...                  long-term octave balance 63 Hz-8 kHz, dB re the take's total
//   composite <song.json> <out.wav>    the reference composite of the song's piano notes at
//                                      layer 11: each note from the nearest sampled key's
//                                      recording, resampled (linear) by at most 1.5 semitones,
//                                      faded at its key up at the harness's damper rate
//                                      (T60 0.05 + 0.35 (1 - (key - 21) / 87)^2 s). Judging only:
//                                      it knows nothing of notes interacting.
//   chords <song.json> <reference.wav> <engine.wav> ...
//                                      per octave band, engine minus reference (each re its own
//                                      whole-song total), in windows after each chord's onset:
//                                      0-30 ms, 30-150 ms, 150-500 ms, 0.5-1.5 s, 1.5-3 s (a window
//                                      is used only while the chord's keys are down and before the next chord)
import fs from 'node:fs';
import { readWav, biquad } from './wav.mjs';
import { strike } from './bands.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const OCT = [63, 125, 250, 500, 1000, 2000, 4000, 8000];
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const db = x => 10 * Math.log10(x + 1e-30);
const bandSig = (x, rate, fc) => { const lo = fc / Math.SQRT2, hi = fc * Math.SQRT2; let y = biquad(biquad(x, 'hp', lo, rate), 'hp', lo, rate); return hi < rate / 2.2 ? biquad(biquad(y, 'lp', hi, rate), 'lp', hi, rate) : y; };
const bandsOf = w => OCT.map(fc => w.ch.slice(0, 2).map(c => bandSig(c, w.rate, fc)));
const energy = (chs, a, b) => { let e = 0; for (const c of chs) for (let i = Math.max(0, a); i < Math.min(c.length, b); i++) e += c[i] * c[i]; return e; };
function songNotes(path) { const s = JSON.parse(fs.readFileSync(path)), spb = 60 / s.bpm, t = s.sound.tracks.findIndex(x => x.controls.instrument === 'note-piano');
  return s.layers.filter(l => Math.round(l.track) === t).flatMap(l => l.notes.map(n => ({ k: Math.round(n.midi), v: n.velocity, at: n.beat * spb, dur: n.duration * spb }))).sort((a, b) => a.at - b.at); }
const cmd = process.argv[2];
if (cmd === 'balance') {
  for (const p of process.argv.slice(3)) { const w = readWav(p), B = bandsOf(w), n = w.ch[0].length, tot = energy(w.ch.slice(0, 2), 0, n);
    console.log(`${p.split('/').slice(-2).join('/').padEnd(28)} ` + B.map((b, i) => `${OCT[i]}:${(db(energy(b, 0, n)) - db(tot)).toFixed(1)}`).join(' ')); }
}
if (cmd === 'composite') {
  const notes = songNotes(process.argv[3]), rate = 48000, end = Math.max(...notes.map(n => n.at + n.dur)) + 3;
  const out = [new Float32Array(Math.round(end * rate)), new Float32Array(Math.round(end * rate))];
  const cache = {};
  for (const n of notes) {
    const src = 21 + 3 * Math.round((n.k - 21) / 3), ratio = 2 ** ((n.k - src) / 12), nm = names[src % 12] + (Math.floor(src / 12) - 1);
    const w = (cache[src] ??= readWav(A + `ref16/${nm}v11.wav`)); const s0 = (cache['s' + src] ??= strike(w)); // each recording placed at its strike
    const t60 = 0.05 + 0.35 * (1 - (n.k - 21) / 87) ** 2, up = Math.round(n.dur * rate), len = Math.min(Math.round((w.ch[0].length - 1) / ratio), up + Math.round(t60 * rate * 1.5));
    const at = Math.round(n.at * rate);
    for (let c = 0; c < 2; c++) { const x = w.ch[Math.min(c, w.ch.length - 1)]; for (let i = 0; i < len && at + i < out[c].length; i++) { const p = s0 + i * ratio, j = Math.floor(p), f = p - j; const v = x[j] * (1 - f) + (x[j + 1] ?? 0) * f; const g = i < up ? 1 : 10 ** (-3 * (i - up) / (t60 * rate)); out[c][at + i] += v * g; } }
  }
  // write float wav
  const n = out[0].length, buf = Buffer.alloc(44 + n * 8);
  buf.write('RIFF', 0); buf.writeUInt32LE(36 + n * 8, 4); buf.write('WAVEfmt ', 8); buf.writeUInt32LE(16, 16); buf.writeUInt16LE(3, 20); buf.writeUInt16LE(2, 22); buf.writeUInt32LE(rate, 24); buf.writeUInt32LE(rate * 8, 28); buf.writeUInt16LE(8, 32); buf.writeUInt16LE(32, 34); buf.write('data', 36); buf.writeUInt32LE(n * 8, 40);
  for (let i = 0; i < n; i++) { buf.writeFloatLE(out[0][i], 44 + 8 * i); buf.writeFloatLE(out[1][i], 48 + 8 * i); }
  fs.writeFileSync(process.argv[4], buf); console.log('composite of', notes.length, 'notes');
}
if (cmd === 'chords') {
  const notes = songNotes(process.argv[3]);
  const onsets = []; for (const n of notes) if (!onsets.length || n.at - onsets[onsets.length - 1] > 0.03) onsets.push(n.at);
  // a window counts only while the chord's keys are all down and before the next chord
  // (after a key up the reference has the harness's made-up damper, not a measurement)
  const until = onsets.map((t, oi) => Math.min(onsets[oi + 1] ?? 1e9, ...notes.filter(n => Math.abs(n.at - t) <= 0.03).map(n => n.at + n.dur)));
  // pass 11 (the song judge): ONSETS=sampled scores only the onsets whose
  // notes all land on sampled keys (each its own recording in the composite,
  // not a re-pitched neighbour); the other onsets still bound the windows
  if (process.env.ONSETS === 'sampled') { const smp = k => k >= 21 && k <= 105 && (k - 21) % 3 === 0; const keep = onsets.map(t => notes.filter(n => Math.abs(n.at - t) <= 0.03).every(n => smp(n.k)));
    for (let i = onsets.length - 1; i >= 0; i--) if (!keep[i]) { onsets.splice(i, 1); until.splice(i, 1); } }
  const WIN = [[0, 0.03], [0.03, 0.15], [0.15, 0.5], [0.5, 1.5], [1.5, 3]];
  // each file's lag: its first strike (strike(): the first 1 ms frame within 20 dB of the loudest
  // of the first 400 ms) against the first onset; windows are shifted by it
  const prof = p => { const w = readWav(p), r = w.rate, B = bandsOf(w), tot = energy(w.ch.slice(0, 2), 0, w.ch[0].length);
    const lag = strike(w) / r - onsets[0]; console.error(`${p.split('/').pop()}: lag ${(lag * 1e3).toFixed(1)} ms`);
    return WIN.map(([a, b]) => OCT.map((_, bi) => { let e = 0, m = 0; onsets.forEach((t, oi) => { if (t + b > until[oi]) return; e += energy(B[bi], Math.round((t + lag + a) * r), Math.round((t + lag + b) * r)); m++; }); return m ? db(e / m) - db(tot) : NaN; })); };
  const ref = prof(process.argv[4]);
  const counts = WIN.map(([a, b]) => onsets.filter((t, oi) => t + b <= until[oi]).length);
  for (const p of process.argv.slice(5)) { const e = prof(p);
    console.log(`\n${p.split('/').slice(-2).join('/')}: engine minus reference, dB (each re its own whole-song total); bands ${OCT.join(' ')} Hz`);
    WIN.forEach(([a, b], wi) => console.log(`  ${(a * 1e3).toFixed(0).padStart(4)}-${(b * 1e3).toFixed(0).padEnd(4)} ms (${String(counts[wi]).padStart(2)} chords): ` + OCT.map((_, bi) => (e[wi][bi] - ref[wi][bi]).toFixed(1).padStart(6)).join(''))); }
}
