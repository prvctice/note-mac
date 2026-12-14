// LIVE.md pass 10, A: the top keys' energy in 0.05-0.6 s and 0.6-1.5 s
// after the strike (pass 3's measure for problem 7), engine (voice, held 4 s)
// minus recording, each re its own 0-50 ms energy so the absolute gain
// cancels. usage: node top-energy.mjs <tag> <layer>
import { readWav } from './wav.mjs';
import { strike } from './bands.mjs';
const A = new URL('../../../../../artifacts/piano-live/', import.meta.url).pathname.replace(/%20/g, ' ');
const [tag, L] = [process.argv[2], +process.argv[3]];
const names = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const en = (p) => { const w = readWav(p), s = strike(w), r = w.rate; const e = (a, b) => { let x = 0; for (const c of w.ch.slice(0, 2)) for (let i = s + Math.round(a * r); i < s + Math.round(b * r); i++) x += (c[i] ?? 0) ** 2; return 10 * Math.log10(x + 1e-30); }; const e0 = e(0, 0.05); return [e(0.05, 0.6) - e0, e(0.6, 1.5) - e0]; };
console.log(`${tag} layer ${L}: engine - recording, 0.05-0.6 s / 0.6-1.5 s, each re its first 50 ms (dB)`);
console.log([81, 84, 87, 90, 93, 96, 99, 102, 105].map(k => { const nm = names[k % 12] + (Math.floor(k / 12) - 1); const r = en(A + `ref16/${nm}v${L}.wav`), e = en(A + `p8/n/${tag}-voice-${k}-${L}.wav`); return `${nm} ${(e[0] - r[0]).toFixed(1)}/${(e[1] - r[1]).toFixed(1)}`; }).join('  '));
