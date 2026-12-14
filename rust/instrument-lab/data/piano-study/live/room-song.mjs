// LIVE.md 13 (the room): what the room does to the owner's song, against the same render
// with the room removed (so the reference cancels; pass 10's measures).
// usage: node room-song.mjs <song.json> <noroom.wav> <with-room.wav> ...
// Per chord (onsets 30 ms apart), windows after the onset while its keys are down and before
// the next chord: 0-30, 30-150, 150-500, 500-1500 ms. Per file, energies summed over chords.
//   weight = (63 + 125 Hz octaves, mean dB) - (250 + 500, mean dB), per window;
//   twang  = the 1 and 2 kHz octaves' energy in 0.5-1.5 s minus in 0-150 ms, dB;
// printed as with-room minus noroom (dB): what the room adds.
import fs from 'node:fs';
import { readWav, biquad } from './wav.mjs';
import { strike } from './bands.mjs';
const OCT = [63, 125, 250, 500, 1000, 2000];
const db = x => 10 * Math.log10(x + 1e-30);
const bandSig = (x, rate, fc) => { const lo = fc / Math.SQRT2, hi = fc * Math.SQRT2; const y = biquad(biquad(x, 'hp', lo, rate), 'hp', lo, rate); return biquad(biquad(y, 'lp', hi, rate), 'lp', hi, rate); };
const [songPath, ...files] = process.argv.slice(2);
const s = JSON.parse(fs.readFileSync(songPath)), spb = 60 / s.bpm, t = s.sound.tracks.findIndex(x => x.controls.instrument === 'note-piano');
const notes = s.layers.filter(l => Math.round(l.track) === t).flatMap(l => l.notes.map(n => ({ at: n.beat * spb, dur: n.duration * spb }))).sort((a, b) => a.at - b.at);
const onsets = []; for (const n of notes) if (!onsets.length || n.at - onsets[onsets.length - 1] > 0.03) onsets.push(n.at);
const until = onsets.map((o, i) => Math.min(onsets[i + 1] ?? 1e9, ...notes.filter(n => Math.abs(n.at - o) <= 0.03).map(n => n.at + n.dur)));
const WIN = [[0, 0.03], [0.03, 0.15], [0.15, 0.5], [0.5, 1.5], [0, 0.15]];
function profile(p) {
  const w = readWav(p), r = w.rate, lag = strike(w) / r - onsets[0];
  const B = OCT.map(fc => w.ch.slice(0, 2).map(c => bandSig(c, r, fc)));
  return WIN.map(([a, b]) => B.map(chs => { let e = 0; onsets.forEach((o, i) => { if (o + b > until[i]) return; for (const c of chs) for (let k = Math.round((o + lag + a) * r); k < Math.round((o + lag + b) * r); k++) e += c[k] * c[k]; }); return db(e); }));
}
const measures = P => ({ weight: [0, 1, 2, 3].map(w => (P[w][0] + P[w][1]) / 2 - (P[w][2] + P[w][3]) / 2), twang: db(10 ** (P[3][4] / 10) + 10 ** (P[3][5] / 10)) - db(10 ** (P[4][4] / 10) + 10 ** (P[4][5] / 10)) });
const base = measures(profile(files[0]));
console.log(`room effect vs ${files[0].split('/').pop()}: weight 0-30 / 30-150 / 150-500 / 500-1500 ms, twang (dB)`);
for (const f of files.slice(1)) { const m = measures(profile(f));
  console.log(`${f.split('/').pop().padEnd(30)} weight ${m.weight.map((v, i) => (v - base.weight[i]).toFixed(1).padStart(5)).join(' ')}   twang ${(m.twang - base.twang).toFixed(1).padStart(5)}`); }
