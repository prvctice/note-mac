// LIVE.md pass 10: is there a seam between the refit's fitted keys and their
// unfitted neighbours? Every key 21-108 rendered alone at layer 9 (the bare
// voice, rest controls, held 4 s; render loop in LIVE.md). Per key, each
// table partial's band power (decay-fit.mjs takeBands, both channels) summed over
// the guard's windows (decay-guard.mjs WIN); the key's trajectory per window
// group = the energy-weighted mean over partials of (window - first window),
// dB, weights the partials' first 0.4 s energy; and its level = all partials'
// energy in the first window, dB. Then key to key: the step (k+1 minus k)
// and the bump (k minus the mean of k-1 and k+1), grouped by what the keys
// are: fitted (sampled, not Eb, refit modes) or law (everything else).
// Pass 11: TABLES=<json> reads the partial frequencies from those tables (the
// patched tables the renders were made from), roles from the tracked file.
// usage: [TABLES=<json>] node seam.mjs <dir of s-<k>.wav>
import { takeBands } from './decay-fit.mjs';
import { WIN } from './decay-guard.mjs';
import fs from 'node:fs';
const dir = process.argv[2];
const T = JSON.parse(fs.readFileSync(new URL('../../../../instrument/tables/note-grand.json', import.meta.url)));
const TP = process.env.TABLES ? JSON.parse(fs.readFileSync(process.env.TABLES)) : T;
const role = k => T.keys.find(x => x.midi === k).role;
const db = x => 10 * Math.log10(x + 1e-30);
const G = [['early', [1, 2, 3]], ['middle', [4, 5]], ['late', [6]]];
const out = {};
for (let k = 21; k <= 108; k++) {
  const ps = TP.keys.find(x => x.midi === k).partials.map((p, j) => ({ n: j + 1, hz: p[0] })).filter(p => p.hz < 16000); if (!ps.length) continue;
  const b = takeBands(`${dir}/s-${k}.wav`, ps);
  const tr = ps.map((_, j) => WIN.map(([a, z]) => { let e = 0, n = 0; b.t.forEach((t, i) => { if (t >= a && t < z) { e += b.E[j][i]; n++; } }); return n ? e / n : NaN; }));
  const w = tr.map(x => (x[0] + x[1] + x[2] + x[3]) || 0), W = w.reduce((a, c) => a + c, 0);
  // pass 11, second part: a render has no noise floor; takeBands' floor (the
  // between-partial bands over the read span's last 2 s) is, in a 6.5 s
  // render of a bass key, the partials' own sustained leakage, 3-5 dB under
  // their late level, so the late window kept only a few odd partials (C1
  // read -53 dB where its recording reads -13). A window counts unless it is
  // 60 dB under the key's strongest partial's first window (FLOOR=old: as
  // before).
  const top0 = Math.max(...tr.map(x => db(x[0]))), gate = j => (process.env.FLOOR === 'old' ? db(b.floor[j]) + 10 : top0 - 60);
  const g = Object.fromEntries(G.map(([name, wins]) => { let s = 0, ww = 0; tr.forEach((x, j) => { for (const i of wins) if (x[i] > 0 && x[0] > 0 && db(x[i]) > gate(j)) { s += w[j] * (db(x[i]) - db(x[0])); ww += w[j]; } }); return [name, ww ? s / ww : NaN]; }));
  // pass 11: the band sums are unnormalised FFT powers, which grow as the
  // frame length squared, and takeBands' frame halves where the partial
  // spacing passes 450 Hz and 900 Hz (A4 > Bb4, A5 > Bb5): the level is read
  // per sample of frame (/ NFFT^2) so those 6 dB steps are not read as keys'
  const sp = ps.length > 1 ? ps[1].hz - ps[0].hz : 1e9, NF = sp >= 900 ? 1024 : sp >= 450 ? 2048 : 4096;
  out[k] = { role: role(k), level: db(tr.reduce((a, x) => a + (x[0] || 0), 0) / (NF / 4096) ** 2), ...g };
}
fs.writeFileSync(`${dir}/seam.json`, JSON.stringify(out));
const isF = k => out[k]?.role === 'fitted';
const stats = (sel, f) => { const v = []; for (let k = 22; k <= 107; k++) if (out[k] && out[k - 1] && out[k + 1] && sel(k)) { const x = f(k); if (isFinite(x)) v.push(Math.abs(x)); } v.sort((a, c) => a - c); return v.length ? `median ${v[v.length >> 1].toFixed(2)}, 90% ${v[Math.floor(v.length * 0.9)].toFixed(2)}, max ${v[v.length - 1].toFixed(2)} (${v.length})` : '-'; };
for (const m of ['level', 'early', 'middle', 'late']) {
  const bump = k => out[k][m] - (out[k - 1][m] + out[k + 1][m]) / 2;
  const step = k => out[k + 1][m] - out[k][m];
  console.log(`${m.padEnd(6)} bump at fitted keys: ${stats(isF, bump)} | at law keys between law keys: ${stats(k => !isF(k) && !isF(k - 1) && !isF(k + 1), bump)}`);
  console.log(`${''.padEnd(6)} step fitted->law or law->fitted: ${stats(k => isF(k) !== isF(k + 1), step)} | law->law: ${stats(k => !isF(k) && !isF(k + 1), step)}`);
}
// pass 11: the largest key-to-key steps per measure (* fitted)
const NM = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'], nmk = k => NM[k % 12] + (Math.floor(k / 12) - 1) + (isF(k) ? '*' : '');
for (const m of ['level', 'early', 'middle', 'late']) { const st = []; for (let k = 21; k < 108; k++) if (out[k] && out[k + 1] && isFinite(out[k + 1][m] - out[k][m])) st.push([out[k + 1][m] - out[k][m], k]); st.sort((a, b) => Math.abs(b[0]) - Math.abs(a[0]));
  console.log(`largest steps, ${m}: ` + st.slice(0, 5).map(([d, k]) => `${nmk(k)} > ${nmk(k + 1)} ${d > 0 ? '+' : ''}${d.toFixed(1)}`).join(', ')); }
