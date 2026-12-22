// The production engine processor under heavy playing in a real-time AudioContext in the private test Chrome (headless,
// muted): for each stock instrument, 10-note chords with the pedal down, so held keys and release tails pile up to the
// caps, for ~20 s, at the default latency and with latencyHint 'playback'. The processor times each 128-frame quantum
// (tests/web/engine-stress.html: a worker's shared clock; the page is cross-origin isolated by this runner's server)
// and the page reports the median, 99th percentile and worst render time, the quanta over their 2.67 ms budget, and the
// device callbacks over their period; "halfSpeed" is the same with every cost doubled (a machine half as fast).
// A measurement, not a pass/fail test: it prints a table and writes report.json.
//   node tests/web/engine-stress.mjs <note_browser_audio.wasm (feature desktop)> [out dir] [--seconds=20] [--only=0,9]
//     [--hints=interactive,playback] [--relief=off] [--square]   (--square: light playing and the Sound square's moves)
import {copyFileSync, mkdirSync, mkdtempSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {launch, serve} from '../lib/browser.mjs';

const opt = name => process.argv.find(a => a.startsWith('--' + name + '='))?.slice(name.length + 3);
const args = process.argv.slice(2).filter(a => !a.startsWith('--'));
const wasm = args[0];
if (!wasm) throw Error('usage: engine-stress.mjs <wasm> [out] [--seconds=20] [--only=0,9] [--hints=interactive,playback]');
const out = resolve(args[1] || mkdtempSync(join(tmpdir(), 'note-engine-stress-')));
mkdirSync(out, {recursive: true});
copyFileSync(wasm, join(out, 'engine.wasm'));
const relief = opt('relief') !== 'off', square = process.argv.includes('--square');
const seconds = Number(opt('seconds') || 20), only = opt('only')?.split(',').map(Number), hints = (opt('hints') || 'interactive,playback').split(',');
const isolated = {'Cross-Origin-Opener-Policy': 'same-origin', 'Cross-Origin-Embedder-Policy': 'require-corp', 'Cross-Origin-Resource-Policy': 'cross-origin'};
const report = {seconds, runs: []};
let browser, page$, wasm$;
try {
  page$ = await serve(process.cwd(), 0, {headers: isolated});
  wasm$ = await serve(out, 0, {headers: {...isolated, 'Access-Control-Allow-Origin': '*'}});
  browser = await launch({});
  const page = browser.page;
  await page.goto(page$.base + 'tests/web/engine-stress.html');
  await page.waitFor('window.stressReady === true && crossOriginIsolated', {what: 'the stress page, cross-origin isolated'});
  await page.eval(`stressLoad(${JSON.stringify(wasm$.base + 'engine.wasm')})`);
  const ids = ['Studio Piano', 'Piano', 'Phase 77', 'Electric piano', 'Organ', 'Clav', 'Bells', 'Waves', 'Bass', 'Analog synth', 'Strings', 'Star Saw',
    'Reed 71', 'Pocket Bass', 'Parlor Poly'];
  for (const hint of hints) for (let index = 0; index < ids.length; index++) {
    if (only && !only.includes(index)) continue;
    const r = await page.eval(`stressRun(${JSON.stringify({index, count: ids.length, hint, seconds, relief, square})})`);
    r.name = ids[index];
    report.runs.push(r);
    writeFileSync(join(out, 'report.json'), JSON.stringify(report, null, 2) + '\n');
    const f = v => v.toFixed(2);
    console.log(`${hint.padEnd(11)} ${r.name.padEnd(14)} voices ${String(r.maxVoices).padStart(2)}  median ${f(r.medianMs)}  p99 ${f(r.p99Ms)}  p99.9 ${f(r.p999Ms)}  worst ${f(r.worstMs)} ms  over ${r.overruns}/${r.quanta}  callbacks over ${r.callbacksOver}/${r.callbacks} ${JSON.stringify(r.callbackQuanta)}  | half speed: p99 ${f(r.halfSpeed.p99Ms)}, over ${r.halfSpeed.overruns}, callbacks over ${r.halfSpeed.callbacksOver}  (real time ×${r.realTime.toFixed(3)}, base ${(r.baseLatency * 1000).toFixed(1)} ms)${r.relief ? `  relief: engaged ${r.relief.engaged}× (first at ${r.relief.firstAfterSeconds?.toFixed(1) ?? '-'} s), ${r.relief.shed} tails shed` : ''}${r.square ? '  square: ' + r.square.map(m => m.type + ' ' + f(m.worstMs)).join(', ') : ''}`);
  }
} finally {
  writeFileSync(join(out, 'report.json'), JSON.stringify(report, null, 2) + '\n');
  if (browser) await browser.close();
  for (const s of [page$, wasm$]) if (s) await new Promise(r => s.server.close(r));
}
