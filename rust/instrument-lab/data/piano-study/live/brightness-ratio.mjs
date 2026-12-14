// LIVE.md pass 7: the reference's own brightening from layer 1 to 16 (mono centroid over the
// first 60 ms after the onset, as piano.rs velocity() measures the engine), the bound of
// tests/piano_v3.rs a_crescendo_rises_without_a_seam_and_brightens. usage: node brightness-ratio.mjs

const D = new URL('.', import.meta.url).pathname.replace(/%20/g, ' ');
const { readWav } = await import(D + 'wav.mjs'); const { strike } = await import(D + 'bands.mjs');
function fft(re, im) { const n = re.length; for (let i = 1, j = 0; i < n; i++) { let b = n >> 1; for (; j & b; b >>= 1) j ^= b; j ^= b; if (i < j) { [re[i], re[j]] = [re[j], re[i]];[im[i], im[j]] = [im[j], im[i]]; } } for (let l = 2; l <= n; l <<= 1) { const a = -2 * Math.PI / l, wr = Math.cos(a), wi = Math.sin(a); for (let i = 0; i < n; i += l) { let cr = 1, ci = 0; for (let k = 0; k < l / 2; k++) { const ur = re[i + k], ui = im[i + k], vr = re[i + k + l / 2] * cr - im[i + k + l / 2] * ci, vi = re[i + k + l / 2] * ci + im[i + k + l / 2] * cr; re[i + k] = ur + vr; im[i + k] = ui + vi; re[i + k + l / 2] = ur - vr; im[i + k + l / 2] = ui - vi; const t = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = t; } } } }
// mono centroid over the first 60 ms after the onset (as piano.rs velocity(): mono, power-weighted)
const R = new URL('../../../../../artifacts/piano-live/ref16/', import.meta.url).pathname.replace(/%20/g, ' ');
for (const nm of ['C2', 'C4']) { const c = L => { const w = readWav(R + `${nm}v${L}.wav`), on = strike(w), n = Math.round(0.06 * w.rate), N = 4096; const re = new Float64Array(N), im = new Float64Array(N); for (let i = 0; i < n; i++) re[i] = 0.5 * ((w.ch[0][on + i] ?? 0) + (w.ch[1][on + i] ?? 0)); fft(re, im); let a = 0, b = 0; for (let k = 1; k < N / 2; k++) { const e = re[k] ** 2 + im[k] ** 2; a += e * k * w.rate / N; b += e; } return a / b; };
  const cs = [1, 2, 3, 8, 15, 16].map(L => [L, c(L)]); console.log(nm, cs.map(([L, v]) => `L${L} ${v.toFixed(0)}`).join(' '), ` ratio L16/L1 ${(cs[5][1] / cs[0][1]).toFixed(2)}, L16/L2 ${(cs[5][1] / cs[1][1]).toFixed(2)}`); }
