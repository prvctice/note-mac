// LIVE.md pass 7, test 3: what is the flat level at the partials of soft takes?
// Per sampled key: the partials whose loud takes (layers 14-16) stand at
// least 25 dB over their soft takes (layers 1-3): the hammer's growth is
// strong there, so whatever a soft take reads at those partials beyond the
// hammer's share is something else. For them: the soft takes' level over the
// energy between partials (S/B, dB: 0 is noise), how the soft level moves over
// layers 1-5 (dB per layer: the hammer's own growth is several dB per layer
// at these partials, see 'loud slope' over layers 10-16), and whether the key
// has a damper (the tables' damper.damped).
// Also (a) the estimator on noise: the same partial/between bins on white
// noise (synthetic) and on the files' tails.
// usage: node flat-test.mjs
import { HP, SAMPLED, keyOf } from './hammer-data.mjs';
const med = a => { const s = [...a].sort((x, y) => x - y); return s.length ? s[s.length >> 1] : NaN; };
console.log('key  damper  n(partials)  soft S/B dB  soft slope dB/layer (L1-5)  loud slope dB/layer (L10-16)  soft level re floor dB');
for (const k of SAMPLED) {
  const D = HP[k], rows = D[16]; const sb = [], ss = [], ls = [], fl = [];
  for (let i = 0; i < rows.length; i++) {
    const y = L => D[L][i][2], b = L => D[L][i][3], f = L => D[L][i][4];
    const soft = (y(1) + y(2) + y(3)) / 3, loud = (y(14) + y(15) + y(16)) / 3;
    if (loud - soft < 25 || loud - f(16) < 20) continue;
    sb.push(soft - (b(1) + b(2) + b(3)) / 3);
    ss.push((y(5) - y(1)) / 4); ls.push((y(16) - y(10)) / 6); fl.push(soft - (f(1) + f(2) + f(3)) / 3);
  }
  if (!sb.length) continue;
  console.log(`${String(k).padStart(3)}  ${keyOf(k).damper?.damped === false ? 'none ' : 'yes  '}  ${String(sb.length).padStart(3)}  ${med(sb).toFixed(1).padStart(6)}  ${med(ss).toFixed(2).padStart(6)}  ${med(ls).toFixed(2).padStart(6)}  ${med(fl).toFixed(1).padStart(6)}`);
}
