// LIVE.md pass 11: the even keyboard. Every fitted key's partials become
// what the keyboard's law gives at that key, the way the law keys already
// have them (the M2 bake, fit.rs: smooth laws in key for tuning,
// inharmonicity, level, decay and the velocity response; the unison's
// structure, its beat, borrowed from a measured unison and timed by this
// key's decay law). At a fitted key k the law is read from its two
// neighbours k-1 and k+1, which are law keys (held-out keys carry the law
// too), one semitone each side:
//   - partial n's frequency: the geometric mean of the neighbours' (the
//     tuning and B laws are smooth; exact to second order);
//   - its level, velocity term, voicing [a, b], felt strip row and damper
//     rate: the mean of the neighbours';
//   - its unison (the modes and their per-mode pans): ONE neighbour's
//     structure, never a blend (a blend of two donors' beats is no
//     unison), the neighbour whose strongest mode's T60 is nearer the
//     law's; detunes moved with the frequency (cents kept), every T60
//     scaled so the strongest mode's T60 is the law's (the geometric mean
//     of the neighbours' strongest), gains and phases kept;
//   - the partial count: the mean of the neighbours' (the law's), rows
//     past the shorter neighbour from the longer one;
//   - the key's excitation, velocity curve, decay velocity slope, voicing
//     and strip contact: the neighbours' mean.
// Kept as the key's own: rise and delay (already the law's, pass 1b), the
// body, the knock and the longitudinal modes (not partials; measured on
// their own elsewhere). A0 has one neighbour: its law is extrapolated from
// A#0 and B0.
// --keys <list>: only these keys (default: every fitted key).
// usage: node even-law.mjs <tables in> <tables out> [--keys 60,72]
import fs from 'node:fs';
const [inF, outF] = process.argv.slice(2);
const T = JSON.parse(fs.readFileSync(inF, 'utf8'));
const KEYS = process.argv.includes('--keys') ? process.argv[process.argv.indexOf('--keys') + 1].split(',').map(Number) : null;
const K = m => T.keys.find(x => x.midi === m);
const r6 = x => Number(x.toFixed(6));
const dom = p => { let best = null; for (const m of p.slice(3)) if (!best || m[2] > best[2]) best = m; return best[1]; };
// u = 0.5: the mean of a and b; u = -1: extrapolated past a (b - 2 (b - a)... i.e. 2a - b)
const lin = (a, b, u) => (a === undefined ? b : b === undefined ? a : a + u * (b - a));
const mix = (a, b, u) => { if (typeof a === 'number' && typeof b === 'number') return r6(lin(a, b, u)); if (Array.isArray(a) && Array.isArray(b) && a.length === b.length) return a.map((x, i) => mix(x, b[i], u)); return a ?? b; };
// a partial's power over the seam's first window (0.03-0.1 s after the
// strike), its modes summed coherently (one pan: a law key's image), dB:
// a law key's level is the law's energy, not its row's number, since a
// borrowed structure's gains need not sum to one
const E0 = p => { let e = 0, n = 0; for (let t = 0.03; t < 0.1; t += 0.0025) { let re = 0, im = 0; for (const m of p.slice(3)) { const a = m[2] * Math.exp(-6.908 * t / m[1]), w = 2 * Math.PI * m[0] * t + m[3]; re += a * Math.cos(w); im += a * Math.sin(w); } e += re * re + im * im; n++; } return p[1] + 10 * Math.log10(e / n + 1e-30); };
const report = [];
for (const k of T.keys) {
  if (k.role !== 'fitted' || (KEYS && !KEYS.includes(k.midi))) continue;
  const [A, B, u] = k.midi === 21 ? [K(22), K(23), -1] : [K(k.midi - 1), K(k.midi + 1), 0.5];
  const nA = A.partials.length, nB = B.partials.length, count = Math.round(lin(nA, nB, u));
  const parts = [], pans = [], voicing = [], strip = [], damp = [];
  for (let j = 0; j < count; j++) {
    const pa = A.partials[j], pb = B.partials[j];
    const one = pa && pb ? null : (pa ? A : B), pOne = pa ?? pb;
    let hz, lv, vel, src, srcKey, tLaw;
    if (one) { // past the shorter neighbour: the longer one's row, moved by one semitone's ratio
      const ratio = k.midi === 21 ? 2 ** (-1 / 12) : (one === A ? 2 ** (1 / 12) : 2 ** (-1 / 12));
      hz = pOne[0] * ratio; lv = pOne[1]; vel = pOne[2]; src = pOne; srcKey = one; tLaw = dom(pOne);
    } else {
      hz = Math.exp(lin(Math.log(pa[0]), Math.log(pb[0]), u)); lv = lin(pa[1], pb[1], u); vel = lin(pa[2], pb[2], u);
      tLaw = Math.exp(lin(Math.log(dom(pa)), Math.log(dom(pb)), u));
      const near = Math.abs(Math.log(dom(pa) / tLaw)) <= Math.abs(Math.log(dom(pb) / tLaw)) ? 'A' : 'B';
      src = near === 'A' ? pa : pb; srcKey = near === 'A' ? A : B;
    }
    const sc = tLaw / dom(src), fr = hz / src[0];
    const row = [r6(hz), r6(lv), r6(vel), ...src.slice(3).map(m => [r6(m[0] * fr), r6(Math.min(200, m[1] * sc)), m[2], m[3]])];
    // the level: the law's first-window energy (the neighbours' mean, dB)
    if (!process.env.ROW_LEVELS) { const target = one ? E0(pOne) : lin(E0(pa), E0(pb), u); row[1] = r6(lv + target - E0(row)); }
    parts.push(row);
    pans.push(srcKey.image.partials[j]);
    voicing.push(mix(A.voicing[j], B.voicing[j], u)); strip.push(mix(A.strip[j], B.strip[j], u)); damp.push(mix(A.damper.partials[j], B.damper.partials[j], u));
  }
  report.push(`${k.midi}: ${k.partials.length} -> ${count} partials`);
  // KEEP_VOICING=1 (a diagnosis): the key keeps its own velocity response
  // (its voicing and strip rows where it has them, excitation, contacts)
  const KV = process.env.KEEP_VOICING;
  k.partials = parts; k.image.partials = pans;
  k.voicing = KV ? voicing.map((v, j) => k.voicing[j] ?? v) : voicing; k.strip = KV ? strip.map((v, j) => k.strip[j] ?? v) : strip;
  k.damper.partials = k.damper.partials.length ? damp.map(x => x ?? k.damper.partials[k.damper.partials.length - 1]) : []; // an undamped key stays undamped
  if (!KV) for (const f of ['excitation', 'velocity_curve_db', 'decay_velocity_oct', 'voicing_contact', 'strip_contact']) k[f] = mix(A[f], B[f], u);
}
fs.writeFileSync(outF, JSON.stringify(T));
console.log(report.join(' | '));
