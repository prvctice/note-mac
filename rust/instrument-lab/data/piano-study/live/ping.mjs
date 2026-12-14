// LIVE.md pass 11, the owner's "ping" on A: what an A key has in its first
// 300 ms that its neighbours do not. Reads a render of ping-song (single
// notes 3 s apart through the app path, song_render: his.wav at his
// controls, rest.wav at rest), each note found from its scheduled time
// (the first sample within 30 dB of the note's peak in a 60 ms search).
// Per note:
//  - third-octave bands 250 Hz-12.5 kHz over 0-60 ms, dB re the note's
//    whole 0-300 ms energy (the attack's colour);
//  - per partial n (the tables' frequencies), its power in the first 2048
//    samples (0-43 ms) and in 150-300 ms, re the note's strongest partial's
//    first-frame power, and the drop between (how fast it dies);
//  - the largest spectral peak over 1.5-10 kHz in the first frame that is
//    not within 1.5 % of a partial (a non-string tone: knock, body,
//    longitudinal).
// usage: node ping.mjs <render.wav> <song.json> <tables.json> [keys to print, e.g. 56,57,58]
import fs from 'node:fs';
import { readWav, biquad } from './wav.mjs';
const [wavF, songF, tabF, sel] = process.argv.slice(2);
const w = readWav(wavF), r = w.rate, song = JSON.parse(fs.readFileSync(songF)), T = JSON.parse(fs.readFileSync(tabF));
const spb = 60 / song.bpm, notes = song.layers[0].notes.map(n => ({ k: Math.round(n.midi), at: n.beat * spb }));
const db = x => 10 * Math.log10(x + 1e-30);
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const xr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, xi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k + l / 2] = re[i + k] - xr; im[i + k + l / 2] = im[i + k] - xi; re[i + k] += xr; im[i + k] += xi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
const spec = (a, N) => { const P = new Float64Array(N / 2); for (const c of w.ch.slice(0, 2)) { const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < N; i++) re[i] = (c[a + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / N)); fft(re, im); for (let i = 0; i < N / 2; i++) P[i] += re[i] ** 2 + im[i] ** 2; } return P; };
const TO = []; for (let f = 250; f <= 12700; f *= 2 ** (1 / 3)) TO.push(f);
export const out = {};
for (const n of notes) {
  // onset: the first sample over 1 % of the peak in the 60 ms after the scheduled time (+ the app's lag)
  const a0 = Math.round(n.at * r); let pk = 0; for (let i = a0; i < a0 + 0.08 * r; i++) pk = Math.max(pk, Math.abs(w.ch[0][i]));
  let on = a0; while (Math.abs(w.ch[0][on]) < pk * 0.03) on++;
  const seg = (a, b) => w.ch.slice(0, 2).map(c => c.subarray(on + Math.round(a * r), on + Math.round(b * r)));
  let tot = 0; for (const c of seg(0, 0.3)) for (const v of c) tot += v * v;
  const bands = TO.map(fc => { let e = 0; for (const c of w.ch.slice(0, 2)) { const x = c.subarray(on - Math.round(0.02 * r), on + Math.round(0.06 * r)); let y = biquad(biquad(x, 'hp', fc / 2 ** (1 / 6), r, 2.9), 'lp', fc * 2 ** (1 / 6), r, 2.9); for (let i = Math.round(0.02 * r); i < y.length; i++) e += y[i] * y[i]; } return db(e) - db(tot); });
  const N = 2048, df = r / N, P0 = spec(on, N), P1 = spec(on + Math.round(0.15 * r), N), P2 = spec(on + Math.round(0.25 * r), N);
  const key = T.keys.find(x => x.midi === n.k), ps = key.partials.map(p => p[0]).filter(f => f < r / 2.2);
  const band = (P, f) => { let e = 0; for (let i = Math.max(1, Math.floor((f - 1.5 * df) / df)); i <= Math.ceil((f + 1.5 * df) / df); i++) e += P[i] ?? 0; return e; };
  const p0 = ps.map(f => band(P0, f)), top = Math.max(...p0);
  const parts = ps.map((f, j) => ({ n: j + 1, hz: f, l0: db(p0[j]) - db(top), drop: db(band(P2, f)) - db(p0[j]) }));
  // non-partial peak 1.5-10 kHz
  let best = null; for (let i = Math.round(1500 / df); i < Math.min(N / 2 - 1, 10000 / df); i++) { const f = i * df; if (ps.some(p => Math.abs(p - f) < Math.max(0.015 * p, 2 * df))) continue; if (P0[i] > P0[i - 1] && P0[i] >= P0[i + 1] && (!best || P0[i] > best.p)) best = { f, p: P0[i] }; }
  out[n.k] = { bands, parts, alien: best ? { hz: Math.round(best.f), l0: +(db(best.p) - db(top)).toFixed(1), drop: +(db(P2[Math.round(best.f / df)]) - db(best.p)).toFixed(1) } : null };
}
const show = sel ? sel.split(',').map(Number) : Object.keys(out).map(Number);
console.log('third-octave bands over 0-60 ms re the note (0-300 ms), dB: ' + TO.map(f => Math.round(f)).join(' '));
for (const k of show) { const o = out[k]; console.log(`${nm(k).padEnd(4)} ${o.bands.map(x => x.toFixed(0).padStart(4)).join('')}  | alien peak ${o.alien ? `${o.alien.hz} Hz ${o.alien.l0} dB, drop to 250 ms ${o.alien.drop}` : '-'}`); }
if (process.env.PARTS) for (const k of show) console.log(`${nm(k).padEnd(4)} ` + out[k].parts.filter(p => p.l0 > -45).slice(0, 24).map(p => `${p.n}:${p.l0.toFixed(0)}/${p.drop.toFixed(0)}`).join(' '));
// SUMMARY=1: each A against the mean of its two semitone neighbours, the
// attack's third-octave bands 1.6-10 kHz (0-60 ms re the note): the largest
// excess and where, and the mean excess over 2-8 kHz
if (process.env.SUMMARY) { const line = []; for (const a of [45, 57, 69, 81, 48, 60, 72]) { if (!out[a] || !out[a - 1] || !out[a + 1]) continue;
  const ex = TO.map((f, i) => [f, out[a].bands[i] - (out[a - 1].bands[i] + out[a + 1].bands[i]) / 2]).filter(([f]) => f >= 1500 && f <= 10500);
  const mx = ex.reduce((b, x) => (x[1] > b[1] ? x : b)), m28 = ex.filter(([f]) => f >= 1900 && f <= 8500); line.push(`${nm(a)} max +${mx[1].toFixed(1)} at ${Math.round(mx[0])} Hz, 2-8 kHz mean ${(m28.reduce((s, x) => s + x[1], 0) / m28.length).toFixed(1)}`); }
  console.log('SUMMARY ' + line.join(' | ')); }
