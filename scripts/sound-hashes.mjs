#!/usr/bin/env node
// The sound has not changed: every shipped sound (each built-in, signature, stock and kit definition playing one short
// phrase through the app's engine path, and each shipped character on the Rhodes) renders to the same samples as the
// committed baseline, tests/fixtures/render-hashes.txt (rust/instrument-lab/examples/render_hashes.rs). Silent.
//   node scripts/sound-hashes.mjs            compare; prints each sound that changed, exit 1 if any did
//   node scripts/sound-hashes.mjs --update   write today's renders as the new baseline (only for a change you meant)
import {spawnSync} from 'node:child_process';
import {readFileSync, writeFileSync} from 'node:fs';
import {homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const baseline = path.join(root, 'tests/fixtures/render-hashes.txt');
const env = {...process.env, CARGO_TARGET_DIR: rustTarget, PATH: path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin') + path.delimiter + (process.env.PATH || '')};
const r = spawnSync('cargo', ['run', '--release', '--locked', '--quiet', '--manifest-path', 'rust/instrument-lab/Cargo.toml', '--example', 'render_hashes'],
  {cwd: root, env, encoding: 'utf8', maxBuffer: 1 << 26, stdio: ['ignore', 'pipe', 'inherit']});
if (r.status !== 0) { console.error('render_hashes did not run (exit ' + r.status + ')'); process.exit(2); }
// Validate both sides before comparison, including output intended for --update.
// A matching error message is not a sample fingerprint.
function read(text, source) {
  const renders = new Map();
  for (const [i, line] of text.trim().split(/\r?\n/).entries()) {
    const match = /^(.+?)\s+([0-9a-f]{16})\s+([1-9]\d*)$/.exec(line);
    if (!match || renders.has(match[1])) throw new Error(`${source}:${i + 1}: invalid or duplicate render: ${line}`);
    renders.set(match[1], match[2] + ' ' + match[3]);
  }
  return renders;
}
const now = read(r.stdout, 'render_hashes');
if (process.argv.includes('--update')) { writeFileSync(baseline, r.stdout); console.log('Wrote ' + now.size + ' renders to the baseline.'); process.exit(0); }
const was = read(readFileSync(baseline, 'utf8'), baseline);
const changed = [...was.keys()].filter(k => now.has(k) && now.get(k) !== was.get(k));
const gone = [...was.keys()].filter(k => !now.has(k)), added = [...now.keys()].filter(k => !was.has(k));
for (const k of changed) console.log('CHANGED  ' + k);
for (const k of gone) console.log('MISSING  ' + k);
for (const k of added) console.log('NEW      ' + k);
if (changed.length || gone.length || added.length) {
  console.log(`Sound differs from tests/fixtures/render-hashes.txt: ${changed.length} changed, ${gone.length} missing, ${added.length} new of ${was.size}.`);
  process.exit(1);
}
console.log(`PASS sound unchanged: ${now.size} renders match tests/fixtures/render-hashes.txt`);
