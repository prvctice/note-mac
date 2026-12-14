// LIVE.md pass 8, item 2: what each stage of the rest chain does to single
// notes (soft, the laptop's 0.7, loud): level and the balance above 2 kHz
// against below (20-150 ms after the strike), and, for A3, whether what it
// adds above 2 kHz sits at the strings' partials (tone, harmonics of tone)
// or between them (noise): harm.mjs's partial and 'between' energies above
// 2 kHz. Renders with the stage variants of chain-variants.mjs.
// usage: node chain-stages.mjs
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
import { measure as harm } from './harm.mjs';
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const BIN = (process.env.CARGO_TARGET_DIR || (process.env.TMPDIR || '/tmp') + '/note-lab-target') + '/release/examples/piano_live';
const STAGES = ['voice', 'bus', 'eq', 'width', 'sat', 'tape', 'glue', 'app'];
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]];[im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const ur = re[i + k], ui = im[i + k], vr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, vi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + l / 2] = ur - vr; im[i + k + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
const split = (p, t0 = 0.02, t1 = 0.15) => { const w = readWav(p), on = strike(w) + Math.round(t0 * w.rate), n = Math.round((t1 - t0) * w.rate), N = 1 << Math.ceil(Math.log2(n)); let lo = 0, hi = 0;
  for (const c of w.ch.slice(0, 2)) { const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < n; i++) re[i] = (c[on + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / n)); fft(re, im); for (let k = 1; k < N / 2; k++) { const e = re[k] ** 2 + im[k] ** 2; if (k * w.rate / N >= 2000) hi += e; else lo += e; } }
  return { level: 10 * Math.log10((lo + hi) / n), share: 10 * Math.log10(hi / lo) }; };
const dir = A + 'p8/s/'; fs.mkdirSync(dir, { recursive: true });
for (const k of [36, 57, 72]) for (const L of [3, 11, 15]) {
  const row = [];
  for (const s of STAGES) {
    const out = dir + `${s}-${k}-${L}.wav`;
    if (!fs.existsSync(out)) execFileSync(BIN, ['note', out, String(k), String(L), '1.0', A + `p8/defs/${s}.json`], { stdio: 'ignore' });
    const m = split(out); let ton = '';
    if (k === 57) { const h = harm(out, 57); let pe = 0, be = 0; for (const p of h.parts) if (p.hz >= 2000) { pe += 10 ** (p.y / 10); be += 10 ** (p.between / 10); } ton = ` p/b ${(10 * Math.log10(pe / be)).toFixed(1)}`; }
    row.push(`${s} ${m.level.toFixed(1)}/${m.share.toFixed(1)}${ton}`);
  }
  console.log(`key ${k} layer ${L} (level dB / >2k re <2k dB${k === 57 ? ' / partials over between >2k dB' : ''}): ` + row.join(' | '));
}
