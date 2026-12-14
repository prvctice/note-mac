// LIVE.md pass 6: the strike position from the comb in the recordings'
// partial levels. A point strike at x0 (share of the speaking length)
// excites partial n in proportion to sin(n pi x0): partials near n = j / x0
// fall out, at every velocity. Per key: each readable partial's level at
// layers 11 and 15 re a running median over its neighbours (the slow
// spectrum: hammer, board, mics), regressed on 20 log10 |sin(n pi x0)|
// (floored at -30 dB); x0 is the grid value (0.06-0.20) with the best
// correlation. usage: node hammer-comb.mjs > hammer-comb.json
import { SAMPLED, partialsOf } from './hammer-data.mjs';
const out = {};
for (const k of SAMPLED) {
  const ps = partialsOf(k);
  const pts = [];
  for (const li of [2, 3]) {
    const ys = ps.map(p => (p.ok[li] ? p.y[li] : NaN));
    ps.forEach((p, i) => {
      if (!p.ok[li]) return;
      const w = []; for (let j = Math.max(0, i - 4); j <= Math.min(ps.length - 1, i + 4); j++) if (j !== i && !isNaN(ys[j])) w.push(ys[j]);
      if (w.length < 4) return;
      w.sort((a, b) => a - b); pts.push({ n: p.n, e: p.y[li] - w[w.length >> 1] });
    });
  }
  let best = null;
  for (let x = 0.06; x <= 0.2001; x += 0.0005) {
    const c = pts.map(p => 20 * Math.log10(Math.max(Math.abs(Math.sin(p.n * Math.PI * x)), 0.0316)));
    const mc = c.reduce((a, b) => a + b, 0) / c.length, me = pts.reduce((a, p) => a + p.e, 0) / pts.length;
    let sxy = 0, sxx = 0, syy = 0; pts.forEach((p, i) => { sxy += (c[i] - mc) * (p.e - me); sxx += (c[i] - mc) ** 2; syy += (p.e - me) ** 2; });
    const r = sxy / Math.sqrt(sxx * syy + 1e-30);
    if (!best || r > best.r) best = { x0: +x.toFixed(4), r: +r.toFixed(3), slope: +(sxy / sxx).toFixed(2), points: pts.length };
  }
  out[k] = best;
}
console.log(JSON.stringify(out, null, 0).replace(/},/g, '},\n'));
