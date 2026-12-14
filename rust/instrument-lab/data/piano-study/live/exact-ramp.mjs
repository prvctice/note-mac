// LIVE.md pass 11, option B (scored beside the even law, not proposed): the
// fitted keys keep their own refit modes exactly; every law key between two
// fitted keys takes the law (its own modes, as now) plus the two fitted
// neighbours' deviations from the law, interpolated linearly in key, so the
// keyboard ramps from one recorded key to the next instead of stepping.
// Same machinery as even-law.mjs: the deviation of fitted key m on partial
// n is read against the law AT m (even-law.mjs's rows for m): its level as
// first-window energy (modes summed coherently, even-law.mjs E0) and its
// decay as the log ratio of the strongest mode's T60. A law key applies
// them to its own partial n: the level by energy, every mode's T60 scaled;
// its own unison (beat) kept. Partials one neighbour lacks take the other's
// deviation; partials neither has are left. Keys outside the first and
// last fitted keys are left. Held-out keys are law keys here too.
// --smooth <HK> (option A, the law corrected; tried after B showed the
// deviations carry the law's own bias): EVERY key, the fitted keys made law
// included, takes the law plus the fitted keys' deviations smoothed in key
// (a Gaussian of width HK semitones over the fitted keys, per partial
// number, shrunk toward 0 by a prior weight W0 = 0.3 of one key; never
// across A2's trichords or key 90): the deviation shared by neighbouring
// recorded keys is the law's bias and is taken out; what is a key's own is
// left in the table of residuals. Without --cv HK is as given; --cv prints
// the leave-one-fitted-key-out error of the deviations (dB of energy; the
// T60 term in dB of a 1 s decay) for a range of HK. Held-out keys are never
// read.
// usage: node exact-ramp.mjs <tables (today)> <tables with the law at the fitted keys (even-law.mjs)> <tables out>
import fs from 'node:fs';
const [baseF, lawF, outF] = process.argv.slice(2);
const Tb = JSON.parse(fs.readFileSync(baseF, 'utf8')), Tl = JSON.parse(fs.readFileSync(lawF, 'utf8'));
const E0 = p => { let e = 0, n = 0; for (let t = 0.03; t < 0.1; t += 0.0025) { let re = 0, im = 0; for (const m of p.slice(3)) { const a = m[2] * Math.exp(-6.908 * t / m[1]), w = 2 * Math.PI * m[0] * t + m[3]; re += a * Math.cos(w); im += a * Math.sin(w); } e += re * re + im * im; n++; } return p[1] + 10 * Math.log10(e / n + 1e-30); };
const dom = p => p.slice(3).reduce((b, m) => (m[2] > b[2] ? m : b))[1];
const fitted = Tb.keys.filter(k => k.role === 'fitted').map(k => k.midi);
const dev = {}; for (const m of fitted) { const b = Tb.keys.find(x => x.midi === m), l = Tl.keys.find(x => x.midi === m);
  dev[m] = b.partials.map((p, j) => (l.partials[j] ? { e: E0(p) - E0(l.partials[j]), t: Math.log(dom(p) / dom(l.partials[j])), lf: Math.log(p[0]), w: 10 ** (E0(p) / 10) } : null));
  // SHAPE_ONLY=1 (pass 11, second part): the key's own loudness taken out of
  // its deviations (their energy-weighted mean), so only the law's spectral
  // shape is corrected: a recorded key's overall level is its take's (the
  // held-out keys' levels say so: key-level.mjs)
  if (process.env.SHAPE_ONLY) { const ds = dev[m].filter(Boolean), W = ds.reduce((a, d) => a + d.w, 0), mean = ds.reduce((a, d) => a + d.w * d.e, 0) / W; ds.forEach(d => { d.e -= mean; }); } }
const r6 = x => Number(x.toFixed(6));
let n = 0;
const SM = process.argv.includes('--smooth') ? +process.argv[process.argv.indexOf('--smooth') + 1] : 0, W0 = +(process.env.W0 ?? 0.3);
const BREAKS = [45, 90], seg = k => BREAKS.filter(b => k >= b).length;
// HF (env, default: per partial number): the kernel in ln frequency over
// all the fitted keys' partials instead of partial number n against n.
// LEVEL_ONLY=1: only the energy deviation is the law's (the T60 one stays
// the key's own: leave-one-key-out says it does not carry to a neighbour).
const HF = process.env.HF ? +process.env.HF : 0, LEVEL_ONLY = !!process.env.LEVEL_ONLY;
const smooth = (k, j, HK, skip, lf) => { let sw = W0, se = 0, st = 0; for (const m of fitted) { if (m === skip || seg(m) !== seg(k)) continue;
  const near = HF ? dev[m].filter(Boolean).map(d => [d, Math.exp(-0.5 * ((d.lf - lf) / HF) ** 2)]) : (dev[m][j] ? [[dev[m][j], 1]] : []);
  for (const [d, wf] of near) { const w = wf * Math.exp(-0.5 * ((m - k) / HK) ** 2); sw += w; se += w * d.e; st += w * d.t; } } return { e: se / sw, t: LEVEL_ONLY ? 0 : st / sw }; };
if (process.argv.includes('--cv')) for (const HK of [1.5, 3, 4.5, 6, 9, 12, 18, 1e9]) { let s1 = 0, s2 = 0, c = 0; for (const m of fitted) dev[m].forEach((d, j) => { if (!d || j > 15) return; const p = smooth(m, j, HK, m, d.lf); s1 += (d.e - p.e) ** 2; s2 += (8.686 * (d.t - p.t)) ** 2; c++; });
  console.log(`HK ${HK}: leave-one-key-out rms, energy ${Math.sqrt(s1 / c).toFixed(2)} dB, T60 ${Math.sqrt(s2 / c).toFixed(2)} dB-equivalent (partials 1-16; HK 1e9 = one mean per break)`); }
// LAW_ONLY=1 (pass 11, A3): the fitted keys stay exactly as they are (the
// first tables) and only the law keys (held-out ones included) take the
// correction: the law keys' level spectrum rebuilt from the fitted keys
const LAW_ONLY = !!process.env.LAW_ONLY;
if (SM) { const Tout = JSON.parse(JSON.stringify(LAW_ONLY ? Tb : Tl)); let moved = 0;
  for (const k of Tout.keys) { if (k.role === 'excluded' || (LAW_ONLY && k.role === 'fitted')) continue;
    k.partials = k.partials.map((p, j) => { const d = smooth(k.midi, j, SM, null, Math.log(p[0])); if (!isFinite(d.e) || !isFinite(d.t)) return p; moved++;
      const q = [p[0], p[1], p[2], ...p.slice(3).map(m => [m[0], r6(Math.min(200, m[1] * Math.exp(d.t))), m[2], m[3]])]; q[1] = r6(p[1] + (E0(p) + d.e) - E0(q)); return q; }); }
  // KEEP_LOUDNESS=1: the median key's first-window energy kept where it was
  // (the correction's common offset is the engine's calibration against
  // the recordings, not the law's shape): one constant on every level
  let off = 0; if (process.env.KEEP_LOUDNESS) { const keyE = T => T.keys.filter(k => k.role !== 'excluded').map(k => 10 * Math.log10(k.partials.reduce((a, p) => a + 10 ** (E0(p) / 10), 0)));
    const a = keyE(Tl), b = keyE(Tout), d = b.map((x, i) => x - a[i]).sort((x, y) => x - y); off = -d[d.length >> 1];
    for (const k of Tout.keys) if (k.role !== 'excluded') k.partials = k.partials.map(p => [p[0], r6(p[1] + off), ...p.slice(2)]); }
  fs.writeFileSync(outF, JSON.stringify(Tout)); console.log(`A, the law corrected (HK ${SM}, W0 ${W0}): ${moved} partials; common offset put back ${off.toFixed(2)} dB`); process.exit(0); }
for (const k of Tb.keys) { if (k.role === 'fitted' || k.role === 'excluded') continue;
  const lo = [...fitted].reverse().find(m => m < k.midi), hi = fitted.find(m => m > k.midi); if (lo === undefined || hi === undefined) continue;
  const u = (k.midi - lo) / (hi - lo);
  k.partials = k.partials.map((p, j) => { const a = dev[lo][j], b = dev[hi][j]; if (!a && !b) return p;
    const de = a && b ? a.e + u * (b.e - a.e) : (a ?? b).e, dt = a && b ? a.t + u * (b.t - a.t) : (a ?? b).t; n++;
    const q = [p[0], p[1], p[2], ...p.slice(3).map(m => [m[0], r6(Math.min(200, m[1] * Math.exp(dt))), m[2], m[3]])];
    q[1] = r6(p[1] + (E0(p) + de) - E0(q)); return q; }); }
fs.writeFileSync(outF, JSON.stringify(Tb));
console.log(`B: ${n} law-key partials ramped between the exact fitted keys`);
