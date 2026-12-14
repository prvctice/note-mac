// LIVE.md section 27, second part: the owner's "wound tight strings" and
// "just a softer attack maybe" on C3, after its 163 Hz ring is bounded
// (ring-bound.mjs).
//
// The figure ("strike top"): the power at 4-12 kHz in the strike's first
// 25 ms (from 2 ms before) against the power at 80 Hz-2 kHz in its first
// 150 ms, mono, dB. Read on sweep-song.json's render (every key 21-108 at
// 0.7, 2 s apart, held 1.6 s): song_render's rest-stage-0 (the voice and the
// bus; no attitude, no room).
//
// The bound. For each key named in KEYS, where its figure is over the mean
// of its two neighbours' by more than TOL (2 dB), its knock's noise bands
// from 4 kHz up come down by the difference (that is what the 4-12 kHz of
// the strike is: C3's moved 4.2-4.6 dB for a 4.5 dB cut at 0.4, 0.7 and 0.95).
// The strings, the knock's modes and its lower bands stay.
// The noise bands are the knock's own fit; nothing else reads them.
//
// usage: node knock-top.mjs <tables in> <rest-stage-0.wav of sweep-song.json> [<tables out>]  (KEYS=48 by default)
//   without <tables out>: prints the figure for keys 28-84
import fs from 'node:fs';
import { readWav } from './wav.mjs';
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const TOL = +(process.env.TOL ?? 2), KEYS = (process.env.KEYS ?? '48').split(',').map(Number);
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const ur = re[i + k], ui = im[i + k], vr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, vi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + l / 2] = ur - vr; im[i + k + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
function band(m, r, a, b, f1, f2) { const s = Math.round(a * r), n = Math.round((b - a) * r), N = 1 << Math.ceil(Math.log2(n) + 1); const re = new Float64Array(N), im = new Float64Array(N);
  for (let i = 0; i < n; i++) re[i] = (m[s + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / n)); fft(re, im);
  let e = 0; for (let k = 1; k < N / 2; k++) { const f = k * r / N; if (f >= f1 && f < f2) e += re[k] ** 2 + im[k] ** 2; } return e / n; }
export function strikeTop(path) { const w = readWav(path), r = w.rate, m = w.ch[0].map((v, i) => (v + (w.ch[1] ?? w.ch[0])[i]) / 2), out = {};
  // the voice starts 18 ms after the note's time (the app's own scheduling)
  for (let k = 21; k <= 108; k++) { const t = 0.5 + 2 * (k - 21) + 0.018; out[k] = 10 * Math.log10(band(m, r, t - 0.002, t + 0.025, 4000, 12000) / band(m, r, t, t + 0.15, 80, 2000)); }
  return out; }
if (process.argv[1] && process.argv[1].endsWith('knock-top.mjs')) {
  const [inF, wav, outF] = process.argv.slice(2); const fig = strikeTop(wav);
  if (!outF) { for (let k = 28; k <= 84; k++) console.log(`${nm(k).padEnd(4)} ${fig[k].toFixed(1)}`); process.exit(0); }
  let text = fs.readFileSync(inF, 'utf8'); const log = [];
  for (const k of KEYS) { const over = fig[k] - (fig[k - 1] + fig[k + 1]) / 2; if (over <= TOL) { log.push(`${nm(k)}: strike top ${fig[k].toFixed(1)}, neighbours ${fig[k - 1].toFixed(1)} / ${fig[k + 1].toFixed(1)}: within ${TOL} dB`); continue; }
    const cut = Number(over.toFixed(1)); const k0 = text.indexOf(`"midi":${k},`), n0 = text.indexOf('"noise":[', text.indexOf('"knock":', k0)) + '"noise":['.length;
    let depth = 1, p = n0; while (depth > 0) { if (text[p] === '[') depth++; else if (text[p] === ']') depth--; p++; }
    // only the level of each band from 4 kHz is rewritten, in place (the file's own number formatting kept)
    const changed = text.slice(n0, p).replace(/\[([0-9.]+),(-?[0-9.]+),/g, (all, hz, lv) => (Number(hz) >= 4000 ? `[${hz},${Number((Number(lv) - cut).toFixed(2))},` : all));
    text = text.slice(0, n0) + changed + text.slice(p);
    log.push(`${nm(k)}: strike top ${fig[k].toFixed(1)}, neighbours ${fig[k - 1].toFixed(1)} / ${fig[k + 1].toFixed(1)}: knock noise from 4 kHz -${cut} dB`); }
  JSON.parse(text); fs.writeFileSync(outF, text); console.log(log.join('\n')); }
