// LIVE.md pass 11, the owner's ping: each partial's strike against what
// follows, render against recording. Per sampled key and partial (the
// recording's partials, resolved where their spacing exceeds 3 bins of a
// 1024-sample frame, 47 Hz), both strike-aligned (bands.mjs strike), both
// channels: S = power in the 1024-sample Hann frame from the strike
// (0-21 ms) against the mean of the same frame over 30-100 ms (hop 256), dB.
// Excess = S(render) - S(recording): a partial whose strike the engine
// makes much louder than the recording, against its own sustain, is a
// short tone at the strike that the piano does not have. Lists, per key,
// the partials with excess over EX dB (default 8) and weight over -40 dB
// of the key's strongest at the strike.
// usage: node strike-partials.mjs <tag> [EX=8]   (p8/n/<tag>-voice-<k>-9.wav against ref16 layer 9)
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
import { partialsOf } from './harm.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const db = x => 10 * Math.log10(x + 1e-30);
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const xr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, xi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k + l / 2] = re[i + k] - xr; im[i + k + l / 2] = im[i + k] - xi; re[i + k] += xr; im[i + k] += xi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
const N = 1024;
export function strikeRatios(path, k) {
  const w = readWav(path), on = strike(w), df = w.rate / N, ps = partialsOf(k).filter(p => p.hz < 16000);
  const spec = a => { const P = new Float64Array(N / 2); for (const c of w.ch.slice(0, 2)) { const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < N; i++) re[i] = (c[a + i] ?? 0) * (0.5 - 0.5 * Math.cos(2 * Math.PI * (i + 0.5) / N)); fft(re, im); for (let i = 0; i < N / 2; i++) P[i] += re[i] ** 2 + im[i] ** 2; } return P; };
  const S0 = spec(on), later = []; for (let a = on + Math.round(0.03 * w.rate); a + N <= on + Math.round(0.1 * w.rate) + N / 2; a += 256) later.push(spec(a));
  const band = (P, f) => { let e = 0; for (let i = Math.max(1, Math.round(f / df) - 1); i <= Math.round(f / df) + 1; i++) e += P[i] ?? 0; return e; };
  const top = Math.max(...ps.map(p => band(S0, p.hz)));
  return ps.map((p, j) => { const sp = Math.min(j > 0 ? p.hz - ps[j - 1].hz : 1e9, j < ps.length - 1 ? ps[j + 1].hz - p.hz : 1e9); if (sp < 3 * df) return null;
    const s0 = band(S0, p.hz), s1 = later.reduce((a, P) => a + band(P, p.hz), 0) / later.length; return { n: p.n, hz: p.hz, S: db(s0) - db(s1), lvl: db(s0) - db(top), abs: db(s0) }; });
}
if (process.argv[1]?.endsWith('strike-partials.mjs') && !process.argv[2]?.startsWith('--guard')) {
  const tag = process.argv[2], EX = +(process.argv[3] ?? 8); let tot = 0;
  for (let k = 21; k <= 105; k += 3) { const rec = strikeRatios(A + `ref16/${nm(k)}v9.wav`, k), eng = strikeRatios(A + `p8/n/${tag}-voice-${k}-9.wav`, k);
    const bad = rec.map((r, j) => (r && eng[j] && eng[j].lvl > -40 && eng[j].S - r.S > EX ? `${r.n}(${Math.round(r.hz)} Hz) +${(eng[j].S - r.S).toFixed(0)} [${eng[j].lvl.toFixed(0)} dB]` : null)).filter(Boolean);
    tot += bad.length; if (bad.length) console.log(`${nm(k).padEnd(4)} ${bad.join('  ')}`); }
  console.log(`${tag}: ${tot} partials whose strike the render makes over ${EX} dB louder (against their own 30-100 ms) than the recording does`);
}
// --guard <tag> (pass 11, the ping's guard; runs with the lab checks): every
// fitted key's partial over -40 dB at the strike must not be more than
// BOUND (10 dB) louder in the render's strike frame, against the key's
// strongest partial there, than in the recording's own first frame. The
// guards from 30 ms on cannot see a component that is gone by then; this
// one can (today's A3 n20 read +37). Exits 1 on a violation not listed as
// known and open. Known and open: Gb6 n2 (+12.9; +7.8 before the decay
// refit): the whole partial is too loud (its 30-100 ms too), no fast mode,
// a level, not a strike artefact.
// --guard-felt <felt tag> <bare tag> (the felt strip, pass 11): a strip
// softens the blow; it must not make any partial's strike louder than the
// bare hammer's by more than BOUND dB (absolute power in the strike frame,
// same key, same velocity), at any partial within 40 dB of the key's
// strongest. The recordings are bare, so --guard does not apply to felt.
// Known and open: Gb6 n2 (the stray partial --guard lists; its strip lifts it
// 6.4 dB at a quarter of the full 1 mm).
if (process.argv[2] === '--guard-felt') {
  const [ft, bt] = process.argv.slice(3), BOUND = +(process.env.BOUND ?? 6), KNOWN = new Set(['Gb6 n2']); const bad = [], known = [];
  for (let k = 21; k <= 105; k += 3) { const f = strikeRatios(A + `p8/n/${ft}-voice-${k}-9.wav`, k), b = strikeRatios(A + `p8/n/${bt}-voice-${k}-9.wav`, k);
    f.forEach((x, j) => { if (x && b[j] && b[j].lvl > -40 && x.abs - b[j].abs > BOUND) (KNOWN.has(`${nm(k)} n${x.n}`) ? known : bad).push(`${nm(k)} n${x.n} ${Math.round(x.hz)} Hz +${(x.abs - b[j].abs).toFixed(1)} dB`); }); }
  console.log(`felt strike guard (${ft} against ${bt}, bound ${BOUND} dB): ${bad.length ? 'VIOLATES: ' + bad.join(' | ') : 'ok'}${known.length ? `; known and open: ${known.join(' | ')}` : ''}`);
  if (bad.length) process.exit(1);
}
if (process.argv[2] === '--guard') {
  const tag = process.argv[3], BOUND = +(process.env.BOUND ?? 10), KNOWN = new Set(['Gb6 n2']); const bad = [], known = [];
  for (let k = 21; k <= 105; k += 3) { if (k % 12 === 3) continue; const r = strikeRatios(A + `ref16/${nm(k)}v9.wav`, k), e = strikeRatios(A + `p8/n/${tag}-voice-${k}-9.wav`, k);
    r.forEach((x, j) => { if (x && e[j] && e[j].lvl > -40 && e[j].lvl - x.lvl > BOUND) (KNOWN.has(`${nm(k)} n${x.n}`) ? known : bad).push(`${nm(k)} n${x.n} ${Math.round(x.hz)} Hz +${(e[j].lvl - x.lvl).toFixed(1)} dB`); }); }
  console.log(`strike guard (${tag}, bound ${BOUND} dB): ${bad.length ? 'VIOLATES: ' + bad.join(' | ') : 'ok'}${known.length ? `; known and open: ${known.join(' | ')}` : ''}`);
  if (bad.length) process.exit(1);
}
