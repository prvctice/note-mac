// LIVE.md pass 10, A: the guard's decay half.
//
// Changed in pass 10 (its own commit): a slope over 0.05-0.4 s spans less
// than two periods of a 5 Hz beat, so it mostly reads the beat's phase, not
// the decay. Now each partial's ENERGY TRAJECTORY is judged: its band power
// (decay-fit.mjs's band powers, both channels) summed over consecutive
// windows, 0.03-0.1, 0.1-0.2, 0.2-0.3, 0.3-0.4 s (early), 0.4-0.8,
// 0.8-1.5 s (middle) and 1.5-3 s (late), each re the partial's own first
// window, engine minus recording (dB). Per key the errors are averaged over
// partials weighted by the partial's share of the recording's energy in its
// first 0.4 s, so a partial 40 dB down does not vote like the fundamental;
// windows where the recording's band is within 10 dB of its floor are
// skipped. A fitted key violates when its weighted rms error exceeds 2 dB
// early, 3 dB in the middle or 4 dB late.
// --channels: each microphone's trajectory judged on its own (the squared
// errors of left and right averaged), since the unison's beat has its own
// depth and phase at each mic.
// --level (pass 10): the LEVEL judged the same way, from the strike on:
// each partial's window energy against the whole note's first window (all
// partials' energy, 0.03-0.1 s), engine minus recording, so a partial
// that starts too loud or too quiet counts as well as one that decays
// wrongly; windows grouped as above with the first window in "early".
// usage: node decay-guard.mjs <tag> <layer> [--json] [--channels] [--level]
import { takeBands } from './decay-fit.mjs';
import { partialsOf } from './harm.mjs';
import fs from 'node:fs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const T = JSON.parse(fs.readFileSync(new URL('../../../../instrument/tables/note-grand.json', import.meta.url)));
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
export const WIN = [[0.03, 0.1], [0.1, 0.2], [0.2, 0.3], [0.3, 0.4], [0.4, 0.8], [0.8, 1.5], [1.5, 3.0]];
const GROUPS = [['early', [1, 2, 3], 2], ['middle', [4, 5], 3], ['late', [6], 4]];
const db = x => 10 * Math.log10(x + 1e-30);
const CH = process.argv.includes('--channels'), LEVEL = process.argv.includes('--level');
const traj = (tk, j, E = tk.E) => WIN.map(([a, b]) => { let e = 0, n = 0; tk.t.forEach((t, i) => { if (t >= a && t < b) { e += E[j][i]; n++; } }); return n ? e / n : NaN; });
export function keyGuard(k, recPath, engPath) {
  const ps = partialsOf(k).filter(p => p.hz < 16000);
  const r = takeBands(recPath, ps), e = takeBands(engPath, ps);
  const views = CH ? [0, 1].map(c => [ps.map((_, j) => traj(r, j, r.EC[c])), ps.map((_, j) => traj(e, j, e.EC[c]))]) : [[ps.map((_, j) => traj(r, j)), ps.map((_, j) => traj(e, j))]];
  const tr = views[0][0];
  const share = tr.map(x => (x[0] + x[1] + x[2] + x[3]) || 0), tot = share.reduce((a, b) => a + b, 0);
  const out = {};
  const sum0 = m => m.reduce((a, x) => a + (x[0] > 0 ? x[0] : 0), 0);
  for (const [name, wins0] of GROUPS) {
    const wins = LEVEL && name === 'early' ? [0, ...wins0] : wins0;
    let s = 0, w = 0; const worst = [];
    for (const [trv, te] of views) { const R0 = sum0(trv), E0 = sum0(te); ps.forEach((p, j) => { for (const i of wins) { const rv = trv[j][i], ev = te[j][i]; if (!(rv > 0 && ev > 0) || db(rv) < db(r.floor[j]) + 10 || !(trv[j][0] > 0) || !(te[j][0] > 0)) continue;
      const d = LEVEL ? (db(ev) - db(E0)) - (db(rv) - db(R0)) : (db(ev) - db(te[j][0])) - (db(rv) - db(trv[j][0])), wt = share[j] / tot; s += wt * d * d; w += wt; worst.push([wt, p.n, d]); } }); }
    worst.sort((a, b) => b[0] * Math.abs(b[2]) - a[0] * Math.abs(a[2]));
    out[name] = { rms: w ? Math.sqrt(s / w) : NaN, worst: worst.slice(0, 3).map(([, n, d]) => `${n}:${d.toFixed(0)}`) };
  }
  return out;
}
if (process.argv[1]?.endsWith('decay-guard.mjs')) {
  const [tag, L] = [process.argv[2] ?? 'ship', +(process.argv[3] ?? 9)];
  let viol = 0; const lines = [], all = {};
  for (let k = 21; k <= 105; k += 3) {
    const nm = names[k % 12] + (Math.floor(k / 12) - 1), role = T.keys.find(x => x.midi === k).role;
    const g = keyGuard(k, A + `ref16/${nm}v${L}.wav`, A + `p8/n/${tag}-voice-${k}-${L}.wav`); all[k] = g;
    const bad = role === 'fitted' && GROUPS.some(([name, , lim]) => g[name].rms > lim);
    if (bad) viol++;
    lines.push(`${bad ? 'VIOLATES' : role === 'fitted' ? 'ok      ' : `(${role})`.padEnd(8)} ${nm.padEnd(4)} weighted rms ${LEVEL ? 'level' : 'trajectory'} error dB: early ${g.early.rms.toFixed(1)} [${g.early.worst.join(' ')}], middle ${g.middle.rms.toFixed(1)} [${g.middle.worst.join(' ')}], late ${g.late.rms.toFixed(1)}`);
  }
  const mean = (sel, grp) => { const v = Object.entries(all).filter(([k]) => sel(+k)).map(([, g]) => g[grp].rms).filter(x => !isNaN(x)); return (v.reduce((a, b) => a + b, 0) / v.length).toFixed(2); };
  const fitted = k => T.keys.find(x => x.midi === k).role === 'fitted', heldK = k => k % 12 === 3;
  console.log(lines.join('\n') + `\n${viol} fitted keys violate the ${LEVEL ? 'level' : 'decay'} guard (layer ${L}, tag ${tag}); mean early/middle/late: fitted ${['early', 'middle', 'late'].map(g => mean(fitted, g)).join('/')}, held-out ${['early', 'middle', 'late'].map(g => mean(heldK, g)).join('/')}`);
  if (process.argv.includes('--json')) fs.writeFileSync(A + `p8/decay-guard-${tag}-${L}.json`, JSON.stringify(all));
}
