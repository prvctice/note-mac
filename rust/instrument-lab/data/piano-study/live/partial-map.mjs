// LIVE.md pass 8, item 1: every sampled key's partials, the voice alone at
// one layer against the key's own recording (harm.mjs's estimator on both,
// 20-150 ms; each re its own fundamental; only partials the recording reads
// 10 dB over the energy between). Per key: the mean difference over
// 0.5-2 kHz and 2-6 kHz, and the worst partial.
// usage: node partial-map.mjs [layer] [tag]
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
import { measure } from './harm.mjs';
import { HP } from './hammer-data.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const BIN = (process.env.CARGO_TARGET_DIR || (process.env.TMPDIR || '/tmp') + '/note-lab-target') + '/release/examples/piano_live';
const L = +(process.argv[2] ?? 9), tag = process.argv[3] ?? 'ship';
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const out = [];
for (let k = 21; k <= 105; k += 3) {
  const nm = names[k % 12] + (Math.floor(k / 12) - 1), wav = A + `p8/n/${tag}-voice-${k}-${L}.wav`;
  if (!fs.existsSync(wav)) execFileSync(BIN, ['note', wav, String(k), String(L), '1.0', A + 'p8/defs/voice.json'], { stdio: 'ignore' });
  const e = measure(wav, k).parts, r = HP[k][L], e1 = e[0].y, r1 = r[0][2];
  const d = e.map((p, i) => ({ hz: p.hz, n: p.n, d: (p.y - e1) - (r[i][2] - r1), ok: r[i][2] - r[i][3] >= 10 && r[i][2] - r[i][4] >= 10 })).filter(x => x.ok && x.n > 1);
  const band = (a, b) => { const s = d.filter(x => x.hz >= a && x.hz < b); return s.length ? (s.reduce((t, x) => t + x.d, 0) / s.length).toFixed(1) + `(${s.length})` : '-'; };
  const worst = d.reduce((w, x) => (Math.abs(x.d) > Math.abs(w.d) ? x : w), { d: 0, n: 0, hz: 0 });
  out.push(`${nm.padEnd(4)} 0.5-2k ${band(500, 2000).padStart(10)}  2-6k ${band(2000, 6000).padStart(10)}  worst partial ${worst.n} (${Math.round(worst.hz)} Hz) ${worst.d.toFixed(1)}`);
}
console.log(`layer ${L}: voice partials minus the recording's, each re its fundamental (dB; mean per band, readable partials)\n` + out.join('\n'));
