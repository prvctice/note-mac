// LIVE.md pass 11, third part: a law for the strike's first 30 ms.
//
// The measure (onset-judge.mjs): per octave band 63 Hz-8 kHz, the band's
// energy over 0-30 ms after the strike against 30-100 ms, O_b, dB. On the
// recordings (layer 9) O_b is smooth in key: a robust local line in key
// over the fitted keys (+-HALF = 24 keys; the fundamental's octave up)
// predicts the held-out keys to 1.36 dB rms (no law: 2.03; left out one
// fitted key at a time: 1.46). The knock is under 5 % of the engine's
// first 30 ms below 2 kHz (knock-share.mjs) and the recordings' first frame
// is no more broadband than the engine's without its knock: below 4 kHz
// the first 30 ms are the strings.
//
// The law sets, at every key, O_b(engine) = O_b(law). Where the render's
// strike is too weak in a band (the treble: A6-A7 4-5 dB), each partial in
// the band takes a strike mode: one more mode on the partial's own
// frequency and phase, T60 TS = 0.08 s (it is 26 dB down by 30 ms, so it
// is the first 30 ms and hardly the next 70), its power set so the
// partial's first 30 ms (its modes' powers summed, the beat averaged) grow
// by the band's shortfall. Where the strike is too strong, an existing
// strike mode is turned down, or else the partial's fastest string mode
// (its level putting the 30-100 ms back). Closed loop: the renders of the
// tables being corrected give O_b(engine); run it again on the renders of
// its own output. Only fitted keys' recordings are read (the law), and the
// renders (the engine). Held-out keys are judged afterwards
// (onset-judge.mjs).
// usage: node onset-law.mjs <tables in> <dir of s-<k>.wav renders of them (render-keys-lab.sh, layer 9)> <tables out>
import fs from 'node:fs';
import { onset, OCT } from './onset-judge.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nm = k => names[k % 12] + (Math.floor(k / 12) - 1);
const db = x => 10 * Math.log10(x + 1e-30), r6 = x => Number(x.toFixed(6));
const [inF, dir, outF] = process.argv.slice(2);
const T = JSON.parse(fs.readFileSync(inF, 'utf8'));
const HALF = +(process.env.HALF ?? 24), TS = +(process.env.TS ?? 0.08), MAXUP = +(process.env.MAXUP ?? 12);
const f0 = k => 27.5 * 2 ** ((k - 21) / 12);
const fitted = T.keys.filter(k => k.role === 'fitted').map(k => k.midi).filter(k => fs.existsSync(A + `ref16/${nm(k)}v9.wav`));
const O = Object.fromEntries(fitted.map(k => [k, onset(A + `ref16/${nm(k)}v9.wav`).map(b => db(b.e0) - db(b.e1))]));
export function lawO(k, i) { const pts = fitted.filter(m => Math.abs(m - k) <= HALF && OCT[i] * Math.SQRT2 >= f0(m)).map(m => [m - k, O[m][i]]);
  if (pts.length < 2) return pts[0]?.[1] ?? NaN; let sw = 0, sx = 0, sy = 0, sxx = 0, sxy = 0;
  pts.forEach(([x, y]) => { const w = (1 - (Math.abs(x) / (HALF + 1)) ** 3) ** 3; sw += w; sx += w * x; sy += w * y; sxx += w * x * x; sxy += w * x * y; });
  const den = sw * sxx - sx * sx, b = Math.abs(den) > 1e-9 ? (sw * sxy - sx * sy) / den : 0; return (sy - b * sx) / sw; }
// a mode's mean power over [a, z] s (amplitude 1 at the strike, T60 t60)
const pw = (t60, a, z) => { const s = 2 * 6.908 / t60; return (Math.exp(-s * a) - Math.exp(-s * z)) / (s * (z - a)); };
const isStrike = m => Math.abs(m[1] - TS) < 1e-6;
let added = 0, changed = 0, down = 0; const short = [], full = [], dropped = [];
for (const k of T.keys) { if (k.midi >= 108 || !fs.existsSync(`${dir}/s-${k.midi}.wav`)) continue;
  const E = onset(`${dir}/s-${k.midi}.wav`);
  OCT.forEach((fc, i) => { if (fc * Math.SQRT2 < f0(k.midi)) return; const law = lawO(k.midi, i); if (!isFinite(law)) return;
    const delta = Math.min(MAXUP, law - (db(E[i].e0) - db(E[i].e1))); if (Math.abs(delta) < 0.5) return;
    let any = false;
    k.partials = k.partials.map(p => { if (p[0] < fc / Math.SQRT2 || p[0] >= fc * Math.SQRT2) return p; const modes = p.slice(3);
      const strings = modes.filter(m => !isStrike(m)), st = modes.find(isStrike);
      const e0 = strings.reduce((a, m) => a + m[2] * m[2] * pw(m[1], 0, 0.03), 0), s0 = st ? st[2] * st[2] * pw(TS, 0, 0.03) : 0;
      const want = (e0 + s0) * 10 ** (delta / 10) - e0; // the strike mode's power over 0-30 ms after
      if (want <= 0 && !st) { // too strong and no strike mode: the partial's fastest
        // string mode is turned down so its first 30 ms fall by the excess; the
        // row's level then puts its 30-100 ms back (DOWN=0: left, as before)
        if (delta >= 0 || process.env.DOWN === '0') { if (delta < 0) short.push(`${k.midi}@${fc}`); return p; }
        const fi = strings.reduce((b, m, q) => (m[1] < strings[b][1] ? q : b), 0), mf = strings[fi], pf = pw(mf[1], 0, 0.03);
        const g2 = Math.max(0, mf[2] * mf[2] + (e0 * 10 ** (delta / 10) - e0) / pf);
        const ns = strings.map((m, q) => (q === fi ? [m[0], m[1], r6(Math.sqrt(g2)), m[3]] : m));
        const e1 = ms => ms.reduce((a, m) => a + m[2] * m[2] * pw(m[1], 0.03, 0.1), 0);
        any = true; down++; return [p[0], r6(p[1] + db(e1(strings)) - db(e1(ns))), p[2], ...ns]; }
      const g = Math.sqrt(Math.max(0, want) / pw(TS, 0, 0.03)); any = true;
      if (st) return [...p.slice(0, 3), ...strings, [st[0], TS, r6(g), st[3]]];
      // the engine holds 3 modes a partial (MODES_PER_PARTIAL): a full partial
      // gives up its least energetic mode if that holds under 5 % of the
      // partial's energy (g^2 T60), else it keeps its strike as it is
      let keep = strings;
      if (strings.length >= 3) { const en = strings.map(m => m[2] * m[2] * m[1]), tot = en.reduce((a, b) => a + b, 0), lo = en.indexOf(Math.min(...en));
        if (process.env.NODROP || en[lo] / tot > 0.05) { full.push(`${k.midi}@${Math.round(p[0])}`); return p; } keep = strings.filter((_, q) => q !== lo); dropped.push(en[lo] / tot); }
      added++; return [...p.slice(0, 3), ...keep, [0, TS, r6(g), strings[0][3]]]; });
    if (any) changed++; });
  // the image: one pan per mode where the partial had one per mode
  k.image.partials = k.image.partials.map((pp, j) => { const n = k.partials[j] ? k.partials[j].length - 3 : 0; if (!pp || pp.length <= 1 || pp.length === n) return pp; return pp.length < n ? [...pp, pp[0]] : pp.slice(0, n); });
}
fs.writeFileSync(outF, JSON.stringify(T));
console.log(`onset law (HALF ${HALF}, strike T60 ${TS} s): ${changed} key-bands moved, ${added} strike modes added, ${down} partials' fastest mode turned down; too strong with no strike mode to turn down: ${short.length} key-bands; partials whose third mode gave way: ${dropped.length} (largest share ${(100 * Math.max(0, ...dropped)).toFixed(1)} %); partials left full: ${full.length}`);
