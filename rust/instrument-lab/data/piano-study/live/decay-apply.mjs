// LIVE.md pass 10, A: write decay-fit.json's two-mode strings into the tables.
// Fitted keys (sampled, not Eb, not C8): every table partial the fit read
// gets two modes in place of its own:
//   [0, 6.908 / s1, 1 / sqrt(1 + r^2), phase]  and
//   [df, 6.908 / s2, r / sqrt(1 + r^2), phase + phi]
// (the mean power over a beat is the partial's level squared; the first
// mode keeps the table's phase, the second is the fit's relative phase on).
// Every other key (law keys, held-out keys included, the top octave
// included): each partial takes ln s1, ln s2, ln r and |df| interpolated
// linearly in key between its two fitted neighbours, each neighbour read at
// the partial's frequency (log-frequency interpolation over its fitted
// partials, the nearest end outside them); partials beyond both
// neighbours' data keep their modes. This replaces the top keys' per-key
// factors (top-two-stage.json): their modes are now the estimator's.
// --stereo (pass 10): the fitted keys' second component as each microphone
// hears it (decay-fit.mjs pass 3: per channel beat depth r_c and phase
// phi_c, rates shared). The second mode's gain is the channels' rms depth;
// its pan per channel is the first mode's pan moved by r_c / r and phi_c, so
// the engine's left and right beats are the recording's. Partials whose
// image held one pan for all modes get one pan per mode.
// --fit3 (pass 10, the next refit): where decay-fit3.json kept three
// components (BIC against the per-mic pair), the partial takes them, as
// each microphone hears them: rates and beat offsets shared, each channel's
// relative amplitudes (from its energy shares, a_i = sqrt(2 s_i w_i)) and
// phases. Mode gains are the channels' rms relative amplitudes; each mode's
// pan per channel is the first mode's moved by that channel's amplitude
// against the rms and its phase. Other partials as --stereo.
// --fit3-levels (with --fit3): each kept partial's level from the same fit
// that gave its rates (no separate re-match): its starting power at layer
// 9, the mean over the channels of 10^(A9_c/10) (1 + r2_c^2 + r3_c^2) (the
// components' powers at the strike), set against the key's strongest kept
// partial, whose table level stays. The key's overall offset is then set so
// the kept partials' summed energy over 0.03-0.1 s (each mode's power
// e^{-2 s t} times its gain squared, summed) is what the table's own modes
// gave there: the fit fixes the partials' levels against each other and
// their shapes; the window where both the fit and the old match had data
// fixes the scale (a prompt component's level AT the strike is never the
// anchor).
// --fit3-only: partials the three-component fit did not keep keep their
// shipped modes (the per-mic pair from decay-fit.json is not used; at C3
// its partial 2 renders 26 dB under the recording).
// Pass 11: --fit3 refuses components faster than the fit's first frame
// (UNSEEN, T60 0.1 s; ALLOW_UNSEEN=1 to keep them): see the comment at the
// refusal.
// usage: node decay-apply.mjs <note-grand.json to edit> [--fitted-only] [--stereo] [--fit3 [--fit3-levels] [--fit3-only]]
import fs from 'node:fs';
const here = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const F = JSON.parse(fs.readFileSync(process.env.DECAY_FIT ?? here + 'decay-fit.json'));
const F3 = process.argv.includes('--fit3') ? JSON.parse(fs.readFileSync(process.env.DECAY_FIT3 ?? here + 'decay-fit3.json')) : null;
const LEVELS = process.argv.includes('--fit3-levels');
const file = process.argv[2], fittedOnly = process.argv.includes('--fitted-only'), stereo = process.argv.includes('--stereo');
let text = fs.readFileSync(file, 'utf8'); const t = JSON.parse(text);
const isFitted = k => F[k] && k % 12 !== 3 && k < 108;
const fitted = Object.keys(F).map(Number).filter(isFitted).sort((a, b) => a - b);
// T60 capped at 60 s: a slower stage than that is not measurable in an 8-18 s take
const T60 = s => Math.min(60, 6.908 / s), r4 = x => Number(x.toFixed(4));
const curve = k => F[k].partials.map(q => ({ lf: Math.log(q.hz), l1: Math.log(q.s1), l2: Math.log(q.s2), lr: Math.log(Math.max(q.r, 1e-4)), df: Math.abs(q.df) })).sort((a, b) => a.lf - b.lf);
const readAt = (c, lf) => { if (lf <= c[0].lf) return c[0]; if (lf >= c[c.length - 1].lf) return c[c.length - 1]; for (let i = 1; i < c.length; i++) if (lf <= c[i].lf) { const a = c[i - 1], b = c[i], u = (lf - a.lf) / (b.lf - a.lf); const m = key => a[key] + u * (b[key] - a[key]); return { l1: m('l1'), l2: m('l2'), lr: m('lr'), df: m('df') }; } };
const wrap = x => x - 2 * Math.PI * Math.floor((x + Math.PI) / (2 * Math.PI));
let edited = 0; const refused = new Set();
for (const k of t.keys) {
  let get;
  if (isFitted(k.midi)) { const byN = new Map(F[k.midi].partials.map(q => [q.n, q])); const by3 = new Map((F3?.[k.midi]?.partials ?? []).filter(x => x.keep).map(x => [x.n, x]));
    get = (j, hz) => { const q = byN.get(j + 1); if (!(q && Math.abs(q.hz - hz) < 5)) return null;
      let f3 = by3.get(j + 1);
      // pass 11 (the owner's ping on A): a component faster than the first
      // frame the fit saw (its data start at 30 ms; T60 under UNSEEN, 0.1 s,
      // is 18 dB down by then) has no measured level at the strike, only an
      // extrapolation, and --fit3-levels made that the partial's level (A3
      // n20 -77 -> -31 dB: a 4.6 kHz ping). Refused: the partial keeps its
      // shipped modes, unless ALLOW_UNSEEN=1, and then its strike must be
      // bounded by the recording's first frame (fast-bound.mjs) and pass
      // strike-partials.mjs --guard.
      if (f3 && !process.env.ALLOW_UNSEEN && f3.s.some(sr => 6.908 / sr < +(process.env.UNSEEN ?? 0.1))) { refused.add(`${k.midi}/n${j + 1} (T60 ${Math.min(...f3.s.map(sr => 6.908 / sr)).toFixed(3)} s)`); f3 = null; if (F3 && process.argv.includes('--fit3-only')) return null; }
      if (f3) { const rel = sh => { const a = sh.map((w, i) => Math.sqrt(2 * f3.s[i] * w)); return [a[1] / a[0], a[2] / a[0]]; }; const rL = rel(f3.L.share), rR = rel(f3.R.share), rr = [0, 1].map(i => Math.max(1e-6, Math.sqrt((rL[i] ** 2 + rR[i] ** 2) / 2)));
        const P = f3.A9 ? ([0, 1].map(c => 10 ** (f3.A9[c] / 10) * (1 + (c ? rR : rL)[0] ** 2 + (c ? rR : rL)[1] ** 2)).reduce((a, b) => a + b, 0) / 2) : null;
        return { fit3: { s: f3.s, d: f3.d, rr, P, pans: [0, 1].map(i => [Math.max(rL[i], 1e-9) / rr[i], f3.L.ph[i], Math.max(rR[i], 1e-9) / rr[i], f3.R.ph[i]]) } }; }
      if (F3 && process.argv.includes('--fit3-only')) return null; // the partial keeps its shipped modes
      if (q.three && !process.env.NO_THREE) return { three: q.three }; if (stereo && q.stereo) { const st = q.stereo, rr = Math.sqrt((st.rL ** 2 + st.rR ** 2) / 2); return { s1: st.s1, s2: st.s2, r: rr, df: st.df, phi: 0, pan: [st.rL / rr, st.phL, st.rR / rr, st.phR] }; } return { s1: q.s1, s2: q.s2, r: q.r, df: q.df, phi: q.phi }; }; }
  else if (fittedOnly) continue;
  else { const lo = [...fitted].reverse().find(m => m < k.midi), hi = fitted.find(m => m > k.midi); if (lo === undefined || hi === undefined) continue;
    const u = (k.midi - lo) / (hi - lo), cl = curve(lo), ch = curve(hi), maxf = Math.max(cl[cl.length - 1].lf, ch[ch.length - 1].lf);
    get = (j, hz) => { const lf = Math.log(hz); if (lf > maxf + 0.1) return null; const a = readAt(cl, lf), b = readAt(ch, lf), m = key => (1 - u) * a[key] + u * b[key]; return { s1: Math.exp(m('l1')), s2: Math.exp(m('l2')), r: Math.exp(m('lr')), df: m('df'), phi: 0 }; }; }
  // --fit3-levels: the key's anchor, its strongest kept partial
  let anchor = null;
  if (LEVELS && get) k.partials.forEach((p, j) => { const q = get(j, p[0]); if (q?.fit3?.P > 0 && (!anchor || q.fit3.P > anchor.P)) anchor = { P: q.fit3.P, lv: p[1], acc: [] }; });
  const head = `"midi":${k.midi},"role":"${k.role}"`, at0 = text.indexOf(head);
  const p0 = text.indexOf('"partials":', at0), p1 = text.indexOf(',"body":', p0);
  let seg = text.slice(p0, p1), j = 0; const pans = [];
  seg = seg.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),((?:\[[^\[\]]*\],?)+)\]/g, (m0, hz, lv, vel, modes) => {
    const jj = j; const q = get(j++, +hz); if (!q) return m0;
    if (q.fit3) { // three components per microphone (--fit3)
      const o3 = JSON.parse(`[${modes}]`), ph3 = +o3[0][3], f = q.fit3, G = Math.sqrt(1 + f.rr[0] ** 2 + f.rr[1] ** 2);
      edited++; pans.push([jj, f.pans, 3]);
      const lvOut = anchor && f.P > 0 ? `@@LV${anchor.lv + 10 * Math.log10(f.P / anchor.P)}@@` : lv;
      if (anchor && f.P > 0) { const G2 = 1 + f.rr[0] ** 2 + f.rr[1] ** 2, newShape = [1, f.rr[0] ** 2, f.rr[1] ** 2].map((g2, i) => [g2 / G2, f.s[i]]), oldShape = JSON.parse(`[${modes}]`).map(m => [m[2] * m[2], 6.908 / m[1]]); anchor.acc.push([anchor.lv + 10 * Math.log10(f.P / anchor.P), +lv, newShape, oldShape]); }
      return `[${hz},${lvOut},${vel},[0,${r4(T60(f.s[0]))},${r4(1 / G)},${r4(ph3)}],[${r4(f.d[0])},${r4(T60(f.s[1]))},${r4(f.rr[0] / G)},${r4(ph3)}],[${r4(f.d[1])},${r4(T60(f.s[2]))},${r4(f.rr[1] / G)},${r4(ph3)}]]`; }
    if (q.three) { // three components (decay-fit pass 2b), one pan for all three
      const o3 = JSON.parse(`[${modes}]`), ph3 = +o3[0][3], t = q.three, g3 = Math.sqrt(1 + t.r[0] ** 2 + t.r[1] ** 2);
      edited++; pans.push([jj, null, 3]);
      return `[${hz},${lv},${vel},[0,${r4(T60(t.s[0]))},${r4(1 / g3)},${r4(ph3)}],[${r4(t.d[0])},${r4(T60(t.s[1]))},${r4(t.r[0] / g3)},${r4(wrap(ph3 + t.ph[0]))}],[${r4(t.d[1])},${r4(T60(t.s[2]))},${r4(t.r[1] / g3)},${r4(wrap(ph3 + t.ph[1]))}]]`; }
    const old = JSON.parse(`[${modes}]`), ph = +old[0][3], g = Math.sqrt(1 + q.r * q.r);
    edited++;
    if (q.pan) pans.push([jj, q.pan, Math.max(2, JSON.parse(`[${modes}]`).length)]);
    // the spaced pair's image holds one pan per mode: keep the mode count
    // (a third mode stays, silent)
    const extra = old.slice(2).map(m => `,[${m[0]},${m[1]},0,${m[2] === undefined ? 0 : m[3]}]`).join('');
    return `[${hz},${lv},${vel},[0,${r4(T60(q.s1))},${r4(1 / g)},${r4(ph)}],[${r4(q.df)},${r4(T60(q.s2))},${r4(q.r / g)},${r4(wrap(ph + q.phi))}]${extra}]`;
  });
  if (anchor && anchor.acc.length) {
    const win = sh => { let e = 0; for (let t = 0.03; t < 0.1; t += 0.001) for (const [g2, sr] of sh) e += g2 * Math.exp(-2 * sr * t); return e; };
    let eNew = 0, eOld = 0; for (const [lvN, lvO, nsh, osh] of anchor.acc) { eNew += 10 ** (lvN / 10) * win(nsh); eOld += 10 ** (lvO / 10) * win(osh); }
    const off = 10 * Math.log10(eOld / eNew);
    seg = seg.replace(/@@LV(-?[0-9.e+-]+)@@/g, (_, v) => String(r4(+v + off)));
  }
  text = text.slice(0, p0) + seg + text.slice(p1);
  // the image: one pan per mode where a partial's second mode has its own
  if (pans.length && (stereo || F3 || pans.some(x => !x[1]))) {
    const i0 = text.indexOf('"image":{"partials":[', at0), nextKey = text.indexOf('"midi":', at0 + head.length);
    if (i0 > 0 && (nextKey < 0 || i0 < nextKey)) {
      let pos = i0 + '"image":{"partials":['.length; const groups = [];
      for (let g = 0; g < k.partials.length; g++) { let depth = 0, st = pos; do { const ch = text[pos]; if (ch === '[') depth++; else if (ch === ']') depth--; pos++; } while (depth > 0); groups.push([st, pos]); pos++; }
      for (const [jj, pan, mcount] of pans.reverse()) { const [a, b] = groups[jj]; const cur = JSON.parse(text.slice(a, b)), p0 = cur[0];
        if (!pan) { const list3 = [p0, cur[1] ?? p0, cur[2] ?? p0].slice(0, mcount); text = text.slice(0, a) + JSON.stringify(cur.length === 1 ? list3.map(() => p0) : list3) + text.slice(b); continue; }
        const moved = pn => [r4(Math.max(-60, Math.min(12, p0[0] + 20 * Math.log10(Math.max(pn[0], 1e-3))))), r4(wrap(p0[1] + pn[1])), r4(Math.max(-60, Math.min(12, p0[2] + 20 * Math.log10(Math.max(pn[2], 1e-3))))), r4(wrap(p0[3] + pn[3]))];
        if (Array.isArray(pan[0])) { text = text.slice(0, a) + JSON.stringify([p0, moved(pan[0]), moved(pan[1])]) + text.slice(b); continue; }
        const B = moved(pan);
        const list = [p0, B, ...Array(Math.max(0, mcount - 2)).fill(0).map((_, q) => cur[2 + q] ?? p0)];
        text = text.slice(0, a) + JSON.stringify(list) + text.slice(b); }
    }
  }
}
fs.writeFileSync(file, text);
console.log(`edited ${edited} partials (fitted keys ${fitted.join(' ')})` + (refused.size ? `; refused ${refused.size} unseen fast components: ${[...refused].join(' ')}` : ''));
