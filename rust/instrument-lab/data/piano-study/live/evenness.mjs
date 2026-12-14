// LIVE.md pass 8, item 1: evenness key to key. Every sampled key at a soft,
// the laptop's (velocity 0.7: layer 11) and a loud layer, rendered one note
// at a time through the live path (piano_live `note`) at three points (the
// voice alone, after the attitude chain at rest, after the room:
// chain-variants.mjs) and compared with the key's own recording (the same
// layer). Measured 20-500 ms after the strike, both channels' power: the
// level, and the balance in four bands (<500 Hz, 0.5-2 kHz, 2-6 kHz,
// >6 kHz, dB re the take's total). The map is engine minus recording, with
// each point's keyboard median taken out of the level (the recordings'
// absolute gain is not the engine's), so a hole stands out.
// usage: node evenness.mjs [tag] [tables note]   (renders into
// artifacts/piano-live/p8/n/<tag>-*; writes evenness-<tag>.json there)
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const A = here + '../../../../../artifacts/piano-live/';
const BIN = (process.env.CARGO_TARGET_DIR || (process.env.TMPDIR || '/tmp') + '/note-lab-target') + '/release/examples/piano_live';
const tag = process.argv[2] ?? 'ship';
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const KEYS = [...Array(29)].map((_, i) => 21 + 3 * i), LAYERS = [3, 11, 15], POINTS = ['voice', 'glue', 'app'];
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]];[im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const ur = re[i + k], ui = im[i + k], vr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, vi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + l / 2] = ur - vr; im[i + k + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
export function measure(path, t0 = 0.02, t1 = 0.5) {
  const w = readWav(path), on = strike(w) + Math.round(t0 * w.rate), n = Math.round((t1 - t0) * w.rate), N = 1 << Math.ceil(Math.log2(n));
  const E = [0, 0, 0, 0]; let tot = 0;
  for (const c of w.ch.slice(0, 2)) { const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < n; i++) re[i] = (c[on + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / n)); fft(re, im);
    for (let k = 1; k < N / 2; k++) { const f = k * w.rate / N, e = re[k] ** 2 + im[k] ** 2; tot += e; E[f < 500 ? 0 : f < 2000 ? 1 : f < 6000 ? 2 : 3] += e; } }
  const db = x => 10 * Math.log10(x + 1e-30);
  return { level: db(tot / n), bands: E.map(e => db(e) - db(tot)) };
}
if (process.argv[1]?.endsWith('evenness.mjs')) {
  const dir = A + 'p8/n/'; fs.mkdirSync(dir, { recursive: true });
  const rows = [];
  for (const k of KEYS) {
    const nm = names[k % 12] + (Math.floor(k / 12) - 1);
    for (const L of LAYERS) {
      const rec = measure(A + `ref16/${nm}v${L}.wav`);
      const row = { k, nm, L, rec, eng: {} };
      for (const p of POINTS) {
        const out = dir + `${tag}-${p}-${k}-${L}.wav`;
        if (!fs.existsSync(out)) execFileSync(BIN, ['note', out, String(k), String(L), '1.0', A + `p8/defs/${p}.json`], { stdio: 'ignore' });
        row.eng[p] = measure(out);
      }
      rows.push(row);
    }
  }
  fs.writeFileSync(dir + `evenness-${tag}.json`, JSON.stringify(rows));
  const med = a => { const s = [...a].sort((x, y) => x - y); return s[s.length >> 1]; };
  for (const L of LAYERS) for (const p of POINTS) {
    const R = rows.filter(r => r.L === L), m = med(R.map(r => r.eng[p].level - r.rec.level));
    console.log(`\nlayer ${L}, ${p} (keyboard median engine - recording ${m.toFixed(1)} dB taken out): key  level  | bands <0.5k 0.5-2k 2-6k >6k (engine - recording, dB re total)`);
    console.log(R.map(r => `${r.nm.padEnd(4)} ${(r.eng[p].level - r.rec.level - m).toFixed(1).padStart(5)} | ${r.eng[p].bands.map((b, i) => (b - r.rec.bands[i]).toFixed(1).padStart(5)).join(' ')}`).join('\n'));
  }
}
