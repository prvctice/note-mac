#!/usr/bin/env node
/* The packaged app, driven for real (npm run test:app <suite>). These open windows and take over the Mac, so run them
   only when it is free. Each suite has its own script; what follows the name is passed on (most take --app=<path>,
   the QA build to drive).

     npm run test:app                      list the suites
     npm run test:app -- close             one suite
     npm run test:app -- tempo --app=...   with the script's own options */
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const SCRIPTS = ['close', 'controllers', 'film', 'library', 'make'];
// The workflows of scripts/test-desktop-edits.mjs (its --suite=).
const EDITS = ['edits', 'controls', 'tempo', 'tracks', 'record-controls', 'blackout', 'capture', 'preset-cycle',
  'preset-cycle-drums', 'pattern-cycle', 'parallel-tracks', 'midi', 'load', 'music-capture', 'scenes', 'soak', 'linear',
  'monitoring', 'dense', 'setup-refusal', 'audio', 'sound'];

const [suite, ...rest] = process.argv.slice(2);
if (![...SCRIPTS, ...EDITS].includes(suite)) {
  console.log('usage: npm run test:app -- <suite> [options]\nsuites: ' + [...SCRIPTS, ...EDITS].join(', '));
  process.exit(suite ? 1 : 0);
}
const args = SCRIPTS.includes(suite) ? [`scripts/test-desktop-${suite}.mjs`, ...rest]
  : ['scripts/test-desktop-edits.mjs', '--suite=' + suite, ...rest];
process.exit(spawnSync(process.execPath, args, {cwd: root, stdio: 'inherit'}).status ?? 1);
