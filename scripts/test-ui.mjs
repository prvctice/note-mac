#!/usr/bin/env node
// Every headless UI suite, one test file at a time (npm run test:ui): each `test:ui-*` script in package.json, in its
// order, its `node <file>` steps run one after another (never two Chromes at once). A file a suite shares with an
// earlier one (test:ui-panels inside test:ui-side-panel) runs once. Every file runs whatever failed before it; the
// summary lists each suite and file, and the exit code is 1 when any failed.
//   npm run test:ui            (needs npm run build:ts)
//   node scripts/test-ui.mjs [--only ui-band,ui-fit]
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';

const ROOT = resolve(fileURLToPath(new URL('../', import.meta.url)));
const scripts = JSON.parse(readFileSync(resolve(ROOT, 'package.json'), 'utf8')).scripts;
const args = process.argv.slice(2), at = args.indexOf('--only'), only = at >= 0 ? args[at + 1].split(',') : null;
const suites = Object.entries(scripts).filter(([name]) => name.startsWith('test:ui-') && (!only || only.includes(name.slice(5))));
const ran = new Set(), rows = [];
let failed = 0;
for (const [name, command] of suites) {
  const files = command.split('&&').map(s => s.trim()).map(s => s.match(/^node\s+(\S+)(.*)$/)).filter(Boolean);
  for (const [, file, rest] of files) {
    const key = file + rest;
    if (ran.has(key)) { rows.push({suite: name, file, result: 'ran above'}); continue; }
    ran.add(key);
    const t0 = Date.now();
    console.log(`\n=== ${name}: ${file}${rest}`);
    const r = spawnSync(process.execPath, [file, ...rest.trim().split(/\s+/).filter(Boolean)], {cwd: ROOT, stdio: 'inherit', env: process.env});
    const ok = r.status === 0;
    if (!ok) failed++;
    rows.push({suite: name, file, result: ok ? 'pass' : 'FAIL (' + (r.status ?? r.signal) + ')', seconds: Math.round((Date.now() - t0) / 1000)});
  }
}
console.log('');
console.table(rows);
console.log(failed ? `${failed} test file(s) failed` : 'PASS every headless UI suite');
process.exit(failed ? 1 : 0);
