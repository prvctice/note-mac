// LIVE.md pass 3, problem 7: every partial of every key decays in two
// stages by one physical law (two-stage-law.json, fitted by
// fit-two-stage.mjs on the recordings' fitted keys, measured by
// gather-two-stage.mjs with `piano_live twostage`).
//
// The unison's strings meet at the bridge. Struck together they move
// together (the symmetric mode), which pushes the bridge hard and loses
// its energy into the board fast: the prompt sound. What the mistuning and
// the hammer's unevenness put in the other modes (the strings against each
// other) barely moves the bridge and dies slowly: the aftersound. Measured
// over A0-A7 (fitted keys, layers 7/11/15, 0.03-0.25 s and 0.8-5.5 s):
// - the prompt rate is the string's, not the partial's: ln(-dB/s) rises
//   0.42 per octave of key (x1.52, shorter strings losing faster into the
//   bridge) and does not depend on the partial's frequency (-0.02 per
//   octave): -12 dB/s at E2, -27 at E4, -53 at C6, -80 at C7;
// - the aftersound is slow everywhere (-3 dB/s E2 to -9 at C7);
// - the knee (the aftersound's share at the strike) deepens 3.8 dB per
//   octave up: -7 dB at E2, -18 at E4, -29 at C7.
// The tables' modes per partial keep their frequencies, detunes (the
// beats) and phases; their decays and gains are reset: the strongest mode
// is the symmetric one (prompt rate, share 1 - k of the partial's power),
// the others the aftersound (its rate, sharing k as they did; a partial
// with one mode gets a second, detuned by the key's beat). A recorded key
// keeps its own measured offsets from the law (its mean over partials and
// layers: the curve passes through it); every other key reads the
// curve between its recorded neighbours.
// usage: node two-stage-law.mjs <law.json> <note-grand.json>
import fs from 'node:fs';
const law = JSON.parse(fs.readFileSync(process.argv[2]));
const file = process.argv[3];
let text = fs.readFileSync(file, 'utf8');
const t = JSON.parse(text);
// g(key): through the fitted keys, linear between, flat past the ends.
const g = (F, key) => {
  const ks = Object.keys(F.g).map(Number).sort((x, y) => x - y);
  if (key <= ks[0]) return F.g[ks[0]];
  if (key >= ks.at(-1)) return F.g[ks.at(-1)];
  let i = 0;
  while (ks[i + 1] < key) i++;
  const [a, b] = [ks[i], ks[i + 1]];
  return F.g[a] + (F.g[b] - F.g[a]) * (key - a) / (b - a);
};
const ev = (F, key, f) => g(F, key) + F.c * Math.log2(Math.max(f, 20) / 1000);
const r6 = x => Number(x.toFixed(6));
// LOW: the lowest key the law rewrites (keys under it keep their tables);
// PROMPT_ONLY: rewrite only the prompt mode's decay, keep gains and the
// aftersound modes as the tables have them.
const LOW = Number(process.env.LOW ?? 0);
const PROMPT_ONLY = process.env.PROMPT_ONLY === '1';
for (const k of t.keys) {
  if (k.midi < LOW) continue;
  const head = `"midi":${k.midi},"role":"${k.role}"`;
  const at = text.indexOf(head);
  if (at < 0 || text.indexOf(head, at + 1) >= 0) throw Error('key ' + k.midi);
  const p0 = text.indexOf('"partials":', at), p1 = text.indexOf(',"body":', p0);
  let seg = text.slice(p0, p1), count = 0;
  // the key's beat for a partial with one mode: 0.1-0.6 Hz, fixed per key
  const beat = 0.1 + 0.5 * (((k.midi * 2654435761) >>> 0) % 1000) / 1000;
  seg = seg.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),((?:\[[^\[\]]*\],?)+)\]/g, (m0, hz, lv, vel, modesText) => {
    count++;
    const f = Number(hz);
    const modes = JSON.parse('[' + modesText.replace(/,$/, '') + ']');
    const sp = -Math.exp(ev(law.prompt, k.midi, f));
    const sa = Math.max(-Math.exp(ev(law.after, k.midi, f)), sp * 0.8);
    const knee = Math.min(-1, ev(law.knee, k.midi, f));
    const share = 10 ** (knee / 10);
    const power = modes.reduce((s, m) => s + m[2] * m[2], 0);
    let main = 0;
    modes.forEach((m, i) => { if (m[2] > modes[main][2]) main = i; });
    if (modes.length === 1) modes.push([beat, 1, Math.sqrt(power) * 0.5, 0]);
    const restPower = modes.reduce((s, m, i) => (i === main ? s : s + m[2] * m[2]), 0) || 1;
    if (PROMPT_ONLY) {
      const orig = JSON.parse('[' + modesText.replace(/,$/, '') + ']');
      const out = orig.map((m, i) => (i === main ? `[${m[0]},${r6(Math.min(m[1], 60 / -sp))},${m[2]},${m[3]}]` : `[${m[0]},${m[1]},${m[2]},${m[3]}]`));
      return `[${hz},${lv},${vel},${out.join(',')}]`;
    }
    const out = modes.map((m, i) => {
      const prompt = i === main;
      const gain = prompt ? Math.sqrt(power * (1 - share)) : m[2] * Math.sqrt(power * share / restPower);
      const t60 = 60 / -(prompt ? sp : sa);
      return `[${m[0]},${r6(t60)},${r6(gain)},${m[3]}]`;
    });
    return `[${hz},${lv},${vel},${out.join(',')}]`;
  });
  if (count !== k.partials.length) throw Error(`key ${k.midi}: ${count} of ${k.partials.length}`);
  text = text.slice(0, p0) + seg + text.slice(p1);
}
fs.writeFileSync(file, text);
console.log('two-stage law applied to', t.keys.length, 'keys');
