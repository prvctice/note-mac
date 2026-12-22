// The production engine processor (src/web/engine-processor.js) against Node: every stock instrument plays a scripted
// phrase of page messages (tests/web/engine-script.js: keys, the pedal, the pad and knobs, the Sound square and its
// reset, the volume) in an OfflineAudioContext in the private test Chrome; Node renders the same messages through the
// same session code (src/web/engine-session.js) in 128-frame quanta, applying each at the first quantum at or after its
// frame, as the processor does. The PCM must be byte-identical. Nothing plays aloud.
//   node tests/web/engine-worklet.mjs <note_browser_audio.wasm (feature desktop)> [out-dir]
import assert from 'node:assert/strict';
import {copyFileSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {launch, serve} from '../lib/browser.mjs';
import {EngineSession} from '../../src/web/engine-session.js';
import {engineScript} from './engine-script.js';

// node tests/web/engine-worklet.mjs [wasm] [out]; with no wasm, the engine npm run build makes.
const wasm = process.argv[2] || 'assets/wasm/note_engine.wasm';
const out = resolve(process.argv[3] || mkdtempSync(join(tmpdir(), 'note-engine-worklet-')));
mkdirSync(out, {recursive: true});
copyFileSync(wasm, join(out, 'engine.wasm'));
const root = process.cwd();

function nodeRender(module, index, rate = 48000) {
  const script = engineScript(index, rate);
  const s = new EngineSession(new WebAssembly.Instance(module, {}), rate, 0, 0x5eed);
  const pcm = new Float32Array(script.frames * 2), left = new Float32Array(128), right = new Float32Array(128);
  let next = 0;
  for (let frame = 0; frame < script.frames; frame += 128) {
    while (next < script.messages.length && script.messages[next].at <= frame) s.apply(script.messages[next++]);
    assert.equal(s.render(left, right, 128), 0);
    const n = Math.min(128, script.frames - frame);
    for (let i = 0; i < n; i++) { pcm[2 * (frame + i)] = left[i]; pcm[2 * (frame + i) + 1] = right[i]; }
  }
  const refused = s.refused;
  s.free();
  return {pcm, refused};
}

const report = {cases: []};
let browser, server;
try {
  const module = await WebAssembly.compile(readFileSync(wasm));
  server = await serve(out, 0, {headers: {'Access-Control-Allow-Origin': '*'}});
  browser = await launch({root});
  const page = browser.page;
  await page.goto(page.url('tests/web/engine-worklet.html?mute=1'));
  await page.waitFor('engineReady===true');
  await page.eval(`engineLoad(${JSON.stringify(server.base + 'engine.wasm')})`);
  const catalog = new EngineSession(new WebAssembly.Instance(module, {}), 48000);
  const count = catalog.instruments.length;
  catalog.free();
  for (let index = 0; index < count; index++) {
    const row = await page.eval(`engineRender(${index})`);
    const node = nodeRender(module, index);
    const expected = Buffer.from(node.pcm.buffer), actual = Buffer.alloc(expected.length);
    for (let at = 0; at < actual.length; at += 65536) {
      const n = Math.min(65536, actual.length - at);
      Buffer.from(await page.eval(`engineRead(${at},${n})`), 'base64').copy(actual, at);
    }
    let peak = 0; for (const v of node.pcm) peak = Math.max(peak, Math.abs(v));
    row.peakDb = 20 * Math.log10(peak);
    row.nodeRefused = node.refused;
    row.identical = actual.equals(expected);
    if (!row.identical) {
      const a = new Float32Array(actual.buffer, actual.byteOffset, actual.length / 4);
      let first = -1, max = 0;
      for (let i = 0; i < a.length; i++) { const d = Math.abs(a[i] - node.pcm[i]); if (d > 0 && first < 0) first = i; max = Math.max(max, d); }
      Object.assign(row, {firstDifferingFrame: first >> 1, maxDifferenceDb: 20 * Math.log10(max)});
    }
    report.cases.push(row);
    writeFileSync(join(out, 'report.json'), JSON.stringify(report, null, 2) + '\n');
    assert(peak > 1e-3, row.id + ' is silent');
    assert.equal(row.queued, engineScript(index).messages.length, row.id + ': every message queued before rendering');
    assert.equal(row.refused, node.refused, row.id + ': the same messages refused');
    assert(row.identical, row.id + ': the processor differs from Node ' + JSON.stringify(row));
    console.log(`PASS engine processor ${row.id}: byte-identical to Node at 128-frame quanta (peak ${row.peakDb.toFixed(1)} dBFS, ${row.refused} refused)`);
  }
} finally {
  if (browser) await browser.close();
  if (server) await new Promise(r => server.server.close(r));
}
