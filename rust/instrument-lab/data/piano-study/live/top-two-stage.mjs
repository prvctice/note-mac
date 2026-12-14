// LIVE.md pass 3, problem 7 (the top keys ring too long): corrections to
// the top keys' two stages, from top-two-stage.json:
//   { key: { prompt: s, after_db: d } }  for recorded (fitted) keys,
// `prompt` scaling the decay rate of each partial's strongest (prompt)
// mode, `after_db` the power of its other (aftersound) modes. Fitted on
// the recordings' energy in 0.05-0.6 s and 0.6-1.5 s (layer 11) by
// top-two-stage-fit.sh; every key between two corrected keys (law and
// held-out keys) takes the log-linear interpolation of its neighbours'
// corrections; C6 (84) and below are untouched (anchor: no correction).
// usage: node top-two-stage.mjs <corrections.json> <note-grand.json>
import fs from 'node:fs';
const corr = JSON.parse(fs.readFileSync(process.argv[2]));
const file = process.argv[3];
let text = fs.readFileSync(file, 'utf8');
const t = JSON.parse(text);
const anchors = { 84: { prompt: 1, after_db: 0 }, ...corr };
const ks = Object.keys(anchors).map(Number).sort((a, b) => a - b);
const at = key => {
  if (key <= ks[0]) return anchors[ks[0]];
  if (key >= ks.at(-1)) return anchors[ks.at(-1)];
  let i = 0;
  while (ks[i + 1] < key) i++;
  const [a, b] = [ks[i], ks[i + 1]], w = (key - a) / (b - a);
  return {
    prompt: Math.exp(Math.log(anchors[a].prompt) * (1 - w) + Math.log(anchors[b].prompt) * w),
    after_db: anchors[a].after_db * (1 - w) + anchors[b].after_db * w,
  };
};
const r6 = x => Number(x.toFixed(6));
for (const k of t.keys) {
  if (k.midi <= 84) continue;
  const c = at(k.midi);
  const head = `"midi":${k.midi},"role":"${k.role}"`;
  const p0 = text.indexOf('"partials":', text.indexOf(head)), p1 = text.indexOf(',"body":', p0);
  let seg = text.slice(p0, p1), count = 0;
  seg = seg.replace(/\[(-?[0-9.e+-]+),(-?[0-9.e+-]+),(-?[0-9.e+-]+),((?:\[[^\[\]]*\],?)+)\]/g, (m0, hz, lv, vel, modesText) => {
    count++;
    const modes = JSON.parse('[' + modesText.replace(/,$/, '') + ']');
    let main = 0;
    modes.forEach((m, i) => { if (m[2] > modes[main][2]) main = i; });
    const g = 10 ** (c.after_db / 20);
    const out = modes.map((m, i) => (i === main
      ? `[${m[0]},${r6(m[1] / c.prompt)},${m[2]},${m[3]}]`
      : `[${m[0]},${m[1]},${r6(m[2] * g)},${m[3]}]`));
    return `[${hz},${lv},${vel},${out.join(',')}]`;
  });
  if (count !== k.partials.length) throw Error('key ' + k.midi);
  text = text.slice(0, p0) + seg + text.slice(p1);
}
fs.writeFileSync(file, text);
