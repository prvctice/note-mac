#!/usr/bin/env node
/* The browser suites (npm run test:browser): everything that needs headless Chrome. Nothing else calls it. Each suite
   starts Chrome many times (one per file), so never run it while the owner is at the Mac (it can raise keychain
   prompts and takes minutes to hours).
   1. npm run test:ui: the desktop interface on the fake desktop host, every tests/desktop-ui file;
   2. npm run test:dsp: note-dsp against Web Audio (fmt, clippy, its cargo tests, the compare pages);
   3. npm run test:browser-audio: the web engine (WASM = native), the production worklet, the web host on the dev page
      and on a play build.
     node scripts/test-browser.mjs [--only ui,dsp,browser-audio] */
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const at = process.argv.indexOf('--only'), only = at >= 0 ? process.argv[at + 1].split(',') : null;
const rows = [];
for (const [name, script] of [['ui', 'scripts/test-ui.mjs'], ['dsp', 'scripts/test-dsp.mjs'], ['browser-audio', 'scripts/test-browser-audio.mjs']]) {
  if (only && !only.includes(name)) continue;
  const t = Date.now();
  const r = spawnSync(process.execPath, [script], {cwd: root, stdio: 'inherit', env: process.env});
  rows.push({suite: name, result: r.status === 0 ? 'pass' : 'FAIL (' + (r.status ?? r.signal) + ')', seconds: Math.round((Date.now() - t) / 1000)});
}
console.table(rows);
process.exit(rows.some(r => r.result !== 'pass') ? 1 : 0);
