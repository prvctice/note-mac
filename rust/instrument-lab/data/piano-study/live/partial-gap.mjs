// LIVE.md pass 8: one key's partials, engine against its recording at one
// layer (harm.mjs's estimator on both, 20-150 ms after the strike), each re
// its own fundamental. usage: node partial-gap.mjs <midi> <layer> <engine wav>
import { measure } from './harm.mjs';
import { HP } from './hammer-data.mjs';
const [k, L, wav] = [+process.argv[2], +process.argv[3], process.argv[4]];
const e = measure(wav, k).parts, r = HP[k][L];
const e1 = e[0].y, r1 = r[0][2];
console.log(`key ${k} layer ${L}: partial  Hz  engine-recording dB (each re its fundamental)  [recording over between]`);
const rows = e.map((p, i) => r[i] ? `${p.n} ${Math.round(p.hz)} ${((p.y - e1) - (r[i][2] - r1)).toFixed(1)} [${(r[i][2] - r[i][3]).toFixed(0)}]` : '').filter(Boolean);
console.log(rows.join(' | '));
