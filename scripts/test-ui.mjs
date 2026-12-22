#!/usr/bin/env node
/* Every browser test (npm run test:ui): the interface on the pretend desktop host, the scenes and the web player, in
   headless Chrome, found by folder (scripts/test-files.mjs). It builds first, then runs one file at a time (never two
   Chromes at once). Every file runs whatever failed before it; the exit code is 1 when any failed. All of them take a
   long while, so name what changed when you can.

     npm run test:ui                    everything
     npm run test:ui -- mixer drums     only files whose path under tests/ contains any of the words
     npm run test:ui -- --list          list them and exit */
import {spawnSync} from 'node:child_process';
import {existsSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {browserTests} from './test-files.mjs';

const ROOT = resolve(fileURLToPath(new URL('../', import.meta.url)));
// A file that needs something a fresh copy may not have is skipped, and listed as skipped, without it.
const FFMPEG = {what: 'ffmpeg', there: () => spawnSync('ffmpeg', ['-version'], {stdio: 'ignore'}).status === 0};
const FILMS = {what: 'the films (npm run fetch:media)', there: () => ['signal/assets/collection/c01-1.mp4', 'blue-hour/assets/01.mp4']
  .every(film => existsSync(resolve(ROOT, 'scenes', film)))};
const NEEDS = {'desktop-ui/video-folder.mjs': FFMPEG, 'desktop-ui/shimmer-camera.mjs': FILMS, 'picture-scratch.mjs': FILMS};
// A hung file is stopped after this long.
const TIMEOUT = 20 * 60 * 1000;

const args = process.argv.slice(2), words = args.filter(a => !a.startsWith('--'));
const files = browserTests().filter(f => !words.length || words.some(w => f.includes(w)));
if (args.includes('--list')) { console.log(files.join('\n')); process.exit(0); }
if (!files.length) { console.error('No browser test matches ' + words.join(', ')); process.exit(1); }

const build = spawnSync(process.execPath, ['scripts/build-rust.mjs'], {cwd: ROOT, stdio: 'inherit'});
if (build.status !== 0) { console.error('The build failed; no tests run.'); process.exit(1); }

const rows = [];
for (const file of files) {
  const need = NEEDS[file];
  if (need && !need.there()) { rows.push({file, result: 'skipped: needs ' + need.what}); continue; }
  const started = Date.now();
  console.log('\n=== ' + file);
  const r = spawnSync(process.execPath, ['tests/' + file], {cwd: ROOT, stdio: 'inherit', timeout: TIMEOUT});
  rows.push({file, result: r.status === 0 ? 'pass' : 'FAIL (' + (r.error?.code || (r.status ?? r.signal)) + ')',
    seconds: Math.round((Date.now() - started) / 1000)});
}
console.log('');
console.table(rows);
const failed = rows.filter(r => r.result.startsWith('FAIL'));
console.log(failed.length ? `${failed.length} file(s) failed: ${failed.map(r => r.file).join(', ')}` : 'PASS browser tests');
process.exit(failed.length ? 1 : 0);
