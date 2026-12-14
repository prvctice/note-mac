// LIVE.md section 27, the owner's "tom" on C3: a body-ring group the
// recording does not have, bounded by the recording.
//
// The fault. Each key's `body` (the ring: modes not tied to a string
// partial, a few per third-octave band, struck with the strings) came from
// the first bake (f898872b). On C3 the 160 Hz band's two entries (161.9 and
// 165.3 Hz) sit at -18.15 dB, 2 dB under C3's own fundamental and 7 dB over
// any other ring on the keyboard, with T60 1.14 s and a counter-phase
// 0.06 s component that makes them swell for the first 20-40 ms. That is a
// pitched ~163 Hz tone that blooms after the strike and dies in about a
// second: a mid tom. The recording has none of it: 35-150 ms after the
// strike, between C3's partials at 157-170 Hz, the render is 38-39 dB over
// the recording (layers 9, 11 and 13 alike).
//
// The measure. For every fitted key and every ring group (the entries
// sharing a level and velocity term: one band), the power between the
// key's partials (each partial's +-3 % left out) across the group's span
// (+-3 %), 35-150 ms after the strike, against the key's strongest partial
// line in the same window; render minus recording ("excess"), the mean
// over the layers present.
//
// The bound. A group is cut where its excess is over LIMIT (10 dB, the
// strike guard's scale: ordinary ring-level errors of up to 10 dB are left
// as they are) and it is loud enough to be heard: its level within AUD
// (25 dB) of the key's strongest partial's. The cut is the excess, so the
// band comes to the recording's (closed loop: run again on a render of the
// output until no group's excess is over TOL, 2 dB). Only those groups'
// level_db change; the strings, the knock and every other number stay.
//
// The render: song_render's rest-stage-0 (the voice and the bus, no
// attitude, no room) of ring-song.json (every fitted key at 0.5625, 0.6875
// and 0.8125, 3 s apart, held 2 s; layers 9, 11 and 13).
//
// usage: node ring-bound.mjs <tables in> <rest-stage-0.wav of ring-song.json> [<tables out>]
//   without <tables out>: the guard (exits 1 if a group is over LIMIT and audible)
//   REF16=<dir of <key>v<layer>.wav> (default artifacts/piano-live/ref16)
import fs from 'node:fs';
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const REF = process.env.REF16 ?? A + 'ref16';
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const LIMIT = +(process.env.LIMIT ?? 10), TOL = +(process.env.TOL ?? 2), AUD = +(process.env.AUD ?? 25);
const FITTED = [21, 24, 30, 33, 36, 42, 45, 48, 54, 57, 60, 66, 69, 72, 78, 81, 84, 90, 93, 96, 102, 105], LAYERS = [9, 11, 13];
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const ur = re[i + k], ui = im[i + k], vr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, vi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + l / 2] = ur - vr; im[i + k + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
const mono = w => w.ch[0].map((v, i) => (v + (w.ch[1] ?? w.ch[0])[i]) / 2);
function spec(m, rate, a, b) { const s = Math.round(a * rate), n = Math.round((b - a) * rate), N = 1 << 17; const re = new Float64Array(N), im = new Float64Array(N);
  for (let i = 0; i < n; i++) re[i] = (m[s + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / n)); fft(re, im);
  const P = new Float64Array(N / 2); for (let k = 0; k < N / 2; k++) P[k] = re[k] ** 2 + im[k] ** 2; return { P, df: rate / N }; }
const groupsOf = key => { const g = new Map(); for (const b of key.body) { const id = `${b[1]}/${b[2]}`; if (!g.has(id)) g.set(id, { level: b[1], vdb: b[2], hz: [] }); g.get(id).hz.push(b[0]); } return [...g.values()]; };
function read(S, key) { const parts = key.partials.map(p => p[0]);
  const line = f => { let mx = 0; for (let k = Math.floor(f * 0.99 / S.df); k <= Math.ceil(f * 1.01 / S.df); k++) mx = Math.max(mx, S.P[k]); return mx; };
  const top = Math.max(...parts.slice(0, 30).map(line));
  return groupsOf(key).map(g => { const lo = Math.min(...g.hz) * 0.97, hi = Math.max(...g.hz) * 1.03; let e = 0, n = 0;
    for (let k = Math.ceil(lo / S.df); k <= Math.floor(hi / S.df); k++) { const f = k * S.df; if (parts.some(p => Math.abs(f - p) < p * 0.03)) continue; e += S.P[k]; n++; }
    return n ? 10 * Math.log10(e / top + 1e-30) : null; }); }
// the strike of note i of ring-song.json in the render
const at = (w, m, i) => { const t = 0.5 + 3 * i, a = Math.round(t * w.rate) - 2000; return (a + strike({ rate: w.rate, ch: [w.ch[0].slice(a, a + w.rate * 2), (w.ch[1] ?? w.ch[0]).slice(a, a + w.rate * 2)] })) / w.rate; };
export function excess(tables, renderPath) {
  const w = readWav(renderPath), m = mono(w), out = [];
  FITTED.forEach((midi, j) => { const key = tables.keys.find(k => k.midi === midi); if (!key?.body?.length) return;
    const per = groupsOf(key).map(() => []); let ren0 = null, rec0 = null;
    LAYERS.forEach((layer, li) => { const p = `${REF}/${nm(midi)}v${layer}.wav`; if (!fs.existsSync(p)) return;
      const t = at(w, m, li * FITTED.length + j), E = read(spec(m, w.rate, t + 0.035, t + 0.15), key);
      const rw = readWav(p), rm = mono(rw), s = strike(rw) / rw.rate, R = read(spec(rm, rw.rate, s + 0.035, s + 0.15), key);
      E.forEach((x, g) => { if (x != null && R[g] != null) per[g].push([x, R[g]]); }); });
    const topLevel = Math.max(...key.partials.map(p => p[1]));
    groupsOf(key).forEach((g, gi) => { if (!per[gi].length) return; const ex = per[gi].reduce((a, [x, r]) => a + x - r, 0) / per[gi].length;
      out.push({ midi, g, ex, layers: per[gi].map(([x, r]) => (x - r).toFixed(1)).join('/'), render: per[gi][0][0], rec: per[gi][0][1], audible: g.level >= topLevel - AUD }); }); });
  return out; }
if (process.argv[1] && process.argv[1].endsWith('ring-bound.mjs')) {
  const [inF, wav, outF] = process.argv.slice(2);
  const TEXT = fs.readFileSync(inF, 'utf8'), T = JSON.parse(TEXT);
  const rows = excess(T, wav).sort((a, b) => b.ex - a.ex);
  for (const r of rows.slice(0, +(process.env.TOP ?? 12))) console.log(`${nm(r.midi).padEnd(4)} ring ${Math.round(Math.min(...r.g.hz))}-${Math.round(Math.max(...r.g.hz))} Hz level ${r.g.level.toFixed(2).padStart(7)}${r.audible ? '' : ' (quiet)'}: excess ${r.ex.toFixed(1)} dB (layers ${r.layers})`);
  if (!outF) { const bad = rows.filter(r => r.ex > LIMIT && r.audible); console.log(bad.length ? `ring guard: ${bad.length} audible ring group(s) over the recording by more than ${LIMIT} dB` : 'ring guard: ok'); process.exit(bad.length ? 1 : 0); }
  // the bound: a group over LIMIT (or, on a later pass, one already cut and still over TOL) comes down by its excess.
  // A group is "already cut" when its level is not the input's first-bake value; the loop is driven by RING_CUT=<midi:level,...> of the earlier pass.
  const earlier = new Set((process.env.RING_CUT ?? '').split(',').filter(Boolean));
  const cuts = rows.filter(r => (r.audible && r.ex > LIMIT) || (earlier.has(`${r.midi}:${r.g.level}`) && r.ex > TOL));
  let text = TEXT; const log = [];
  for (const r of cuts) { const lv = Number((r.g.level - r.ex).toFixed(2));
    const k0 = text.indexOf(`"midi":${r.midi},`), b0 = text.indexOf('"body":[', k0), b1 = text.indexOf('"knock":', b0);
    let body = text.slice(b0, b1); const n0 = body.length;
    for (const hz of r.g.hz) { const from = `[${hz},${r.g.level},${r.g.vdb},`, to = `[${hz},${lv},${r.g.vdb},`; if (!body.includes(from)) throw new Error(`${nm(r.midi)}: ring entry ${from} not found as written`); body = body.replace(from, to); }
    text = text.slice(0, b0) + body + text.slice(b0 + n0);
    log.push(`${nm(r.midi)} ring ${Math.round(Math.min(...r.g.hz))}-${Math.round(Math.max(...r.g.hz))} Hz (${r.g.hz.length} entries): ${r.g.level} -> ${lv} dB (excess ${r.ex.toFixed(1)}); next pass RING_CUT includes ${r.midi}:${lv}`); }
  JSON.parse(text);
  fs.writeFileSync(outF, text);
  console.log(log.join('\n') + `\n${log.length} ring group(s) bounded`); }
