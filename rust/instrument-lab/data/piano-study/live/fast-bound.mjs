// LIVE.md pass 11, the owner's ping on A: the decay refit's unseen fast
// components, bounded by the recording's own first frame.
//
// The fault. decay-fit3.mjs fits each partial from 30 ms after the strike
// (the knock gated out). Where its BIC kept three components, the first
// can be far faster than anything it saw: T60 0.02-0.15 s, 99 % of the
// energy share, so 45 dB down by the time its data start. Its level at the
// strike is then an extrapolation of a slope through nothing, and
// decay-apply.mjs --fit3-levels took that extrapolation as the partial's
// level: A3's partial 20 (4.59 kHz) went from -77 to -30.7 dB, A4's 16
// (7.6 kHz) from -85 to -38, A2's 29 (3.3 kHz) from -68 to -18. In the
// recordings those partials sit 33-38 dB lower at the strike than the
// render plays them (strike-partials.mjs). That is the ping: a short tone
// 3-8 kHz at every strike of those keys, dying in 20-40 ms.
//
// The bound. For every fitted key's partial with a mode faster than TMAX
// (0.2 s T60), the partial's power in the strike's first frame (1024
// samples, 0-21 ms; strike-partials.mjs, re the key's strongest partial
// there) is read on the render of the tables and on the recording. Where
// the render is louder by more than TOL (2 dB: Gb3 n14 reads +1.6 at every
// pass whatever its mode does, the knock's share of that frame), against the key's strongest
// partial, the fast mode(s) are
// turned down so the partial's first frame comes to the recording's (the
// other modes, and so the partial's sustain from 30 ms on, untouched; the
// first frame's power taken as the modes' powers at 10 ms, the beat
// averaged). Where the recording does not resolve the partial (spacing
// under 3 bins), the fast mode is held to the power of the partial's other
// modes at 10 ms (no louder at the strike than its own sustain). Closed
// loop: run again on a render of its output.
// usage: node fast-bound.mjs <tables in> <render tag of them (p8/n/<tag>-voice-<k>-9.wav)> <tables out>
import fs from 'node:fs';
import { strikeRatios } from './strike-partials.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const [inF, tag, outF] = process.argv.slice(2);
const TEXT = fs.readFileSync(inF, 'utf8'), T = JSON.parse(TEXT);
const changes = []; // [midi, partial index, new row]: written into the text in place (the file's own number formatting kept)
const TMAX = +(process.env.TMAX ?? 0.2), TOL = +(process.env.TOL ?? 2);
const r6 = x => Number(x.toFixed(6));
const at = (m, t) => m[2] * m[2] * Math.exp(-2 * 6.908 * t / m[1]);
const log = [];
for (const k of T.keys) { if (k.role !== 'fitted') continue;
  const recF = A + `ref16/${nm(k.midi)}v9.wav`, engF = A + `p8/n/${tag}-voice-${k.midi}-9.wav`; if (!fs.existsSync(recF) || !fs.existsSync(engF)) continue;
  const rec = strikeRatios(recF, k.midi), eng = strikeRatios(engF, k.midi);
  k.partials = k.partials.map((p, j) => { const modes = p.slice(3), fast = modes.map((m, q) => (m[1] < TMAX && m[2] > 0 ? q : -1)).filter(q => q >= 0); if (!fast.length) return p;
    const pf = fast.reduce((a, q) => a + at(modes[q], 0.01), 0), po = modes.reduce((a, m, q) => a + (fast.includes(q) ? 0 : at(m, 0.01)), 0);
    // the match by frequency (the recording's partial list is the analysis's own)
    const q = rec.findIndex(x => x && Math.abs(x.hz - p[0]) < 0.01 * p[0]);
    let target; // the fast modes' power at 10 ms after the bound
    if (q >= 0 && eng[q]) { const ex = eng[q].lvl - rec[q].lvl; /* louder at the strike, against the key's strongest partial (not against the partial's own 30-100 ms: where a partial's sustain is missing, as at Gb3 n14, that ratio stays high whatever the strike, and the loop would cut on) */ if (ex <= TOL) return p; target = Math.max(0, (pf + po) * 10 ** (-ex / 10) - po); }
    else { if (pf <= po) return p; target = po; }
    const s = Math.sqrt(target / pf); if (s > 0.99) return p;
    log.push(`${nm(k.midi)} n${j + 1} ${Math.round(p[0])} Hz: fast mode(s) x${s.toFixed(3)} (${(20 * Math.log10(Math.max(s, 1e-6))).toFixed(1)} dB)${q >= 0 ? '' : ' (unresolved: held to its sustain)'}`);
    const row = [p[0], p[1], p[2], ...modes.map((m, qq) => (fast.includes(qq) ? [m[0], m[1], r6(m[2] * s), m[3]] : m))]; changes.push([k.midi, j, row]); return row; }); }
// text surgery: only the changed rows are rewritten
let text = TEXT;
for (const [midi, j, row] of changes) { const at0 = text.indexOf(`"midi":${midi},`); const p0 = text.indexOf('"partials":[', at0) + '"partials":['.length;
  let pos = p0; for (let g = 0; g <= j; g++) { let depth = 0; const st = pos; do { const ch = text[pos]; if (ch === '[') depth++; else if (ch === ']') depth--; pos++; } while (depth > 0); if (g === j) { text = text.slice(0, st) + JSON.stringify(row) + text.slice(pos); break; } pos++; } }
if (JSON.stringify(JSON.parse(text)) !== JSON.stringify(T)) throw new Error('text surgery does not reproduce the edited tables');
fs.writeFileSync(outF, text);
console.log(log.join('\n') + `\n${log.length} partials bounded`);
