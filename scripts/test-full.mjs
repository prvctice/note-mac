#!/usr/bin/env node
/* The full check (npm run test:full): everything that needs no packaged app. Hours from a cold build, and it starts
   headless Chrome many times, so run it when the Mac is free: before a release, or overnight. Nothing plays aloud.

   1. types, third-party notices and the desktop protocol (npm run check);
   2. every Node test, the slow ones too (scripts/test.mjs --slow);
   3. the sound against tests/fixtures/render-hashes.txt;
   4. `cargo test` of every crate (the audio crates' test builds are optimised in their Cargo.toml);
   5. every browser test (scripts/test-ui.mjs);
   6. the web engine: WebAssembly against native, the AudioWorklet and the web host (scripts/test-browser-audio.mjs);
   7. the signal processing comparisons and lint (scripts/test-dsp.mjs);
   8. the toolkit (when packages/node_modules is installed);
   9. the plug-ins (on a Mac with CMake, when a JUCE source is already there: nothing is downloaded).

   A step that cannot run here is listed as skipped. It goes on past a failing step and lists every failure at the end
   (exit 1 if any).
     node scripts/test-full.mjs [--only <word>[,<word>]]   only the steps whose name contains a word */
import {spawnSync} from 'node:child_process';
import {existsSync} from 'node:fs';
import {homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const env = {...process.env, CARGO_TARGET_DIR: rustTarget, CARGO_INCREMENTAL: '0',
  PATH: path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin') + path.delimiter + (process.env.PATH || '')};
const at = process.argv.indexOf('--only'), only = at >= 0 ? process.argv[at + 1].split(',') : null;
const started = performance.now(), rows = [];
const since = t => ((performance.now() - t) / 1000).toFixed(0) + ' s';
const wanted = name => !only || only.some(w => name.includes(w));
function step(name, command, args) {
  if (!wanted(name)) return;
  const t = performance.now();
  console.log('\n== ' + name);
  const r = spawnSync(command, args, {cwd: root, env, stdio: 'inherit'});
  rows.push({step: name, result: r.status === 0 ? 'pass' : 'FAIL (' + (r.status ?? r.signal) + ')', time: since(t)});
}
const node = (name, script, ...args) => step(name, process.execPath, [script, ...args]);
const skip = (name, why) => { if (wanted(name)) rows.push({step: name, result: 'skipped: ' + why, time: ''}); };

node('types', 'scripts/build-ts.mjs', '--noEmit');
node('third-party notices', 'scripts/third-party-notices.mjs', '--check');
node('desktop protocol', 'scripts/generate-desktop-protocol.mjs', '--check');
node('Node tests', 'scripts/test.mjs', '--slow');
node('sound unchanged', 'scripts/sound-hashes.mjs');

for (const [name, manifest, ...extra] of [
  ['note-core', 'rust/Cargo.toml'],
  ['note-visuals', 'rust/Cargo.toml', '--package', 'note-visuals'],
  ['note-dsp', 'rust/dsp/Cargo.toml'],
  ['note-instrument', 'rust/instrument/Cargo.toml'],
  ['instrument-lab', 'rust/instrument-lab/Cargo.toml'],
  ['native-audio', 'rust/native-audio/Cargo.toml'],
  ['web-session', 'rust/web-session/Cargo.toml'],
  ['audio-render', 'rust/audio-render/Cargo.toml'],
  ['audio-control', 'rust/audio-control/Cargo.toml'],
  ['audio-assets', 'rust/audio-assets/Cargo.toml'],
  ['browser-audio', 'rust/browser-audio/Cargo.toml'],
  ['sound-core', 'rust/sound-core/Cargo.toml'],
  ['engine-parity', 'rust/engine-parity/Cargo.toml'],
  ['desktop-protocol', 'rust/desktop-protocol/Cargo.toml'],
  ['note-mp3', 'rust/note-mp3/Cargo.toml'],
  ['native-window', 'rust/native-window/Cargo.toml'],
  ['note-file', 'rust/note-file/Cargo.toml'],
  ['note-mcp', 'rust/note-mcp/Cargo.toml'],
  ['note-plugin', 'rust/note-plugin/Cargo.toml'],
  ['desktop app (src-tauri)', 'src-tauri/Cargo.toml'],
]) step('cargo: ' + name, 'cargo', ['test', '--locked', '--no-fail-fast', '--manifest-path', manifest, ...extra]);

node('browser tests', 'scripts/test-ui.mjs');
// --no-format: rustfmt differences are not a test failure here; running the script directly still checks them.
node('web engine', 'scripts/test-browser-audio.mjs', '--no-format');
node('signal processing comparisons', 'scripts/test-dsp.mjs', '--no-format');

if (existsSync(path.join(root, 'packages/node_modules'))) {
  node('toolkit build', 'packages/build.mjs', '--audio');
  node('toolkit', 'packages/test.mjs');
} else skip('toolkit', 'run npm ci --prefix packages first');

const juce = process.env.NOTE_JUCE_SOURCE ||
  path.join(process.env.NOTE_INSTRUMENT_BUILD || path.join(root, 'artifacts/instrument-build'), 'cmake/_deps/juce-src');
if (process.platform !== 'darwin') skip('plug-ins', 'needs macOS');
else if (spawnSync('cmake', ['--version'], {env}).status !== 0) skip('plug-ins', 'CMake not found');
else if (!existsSync(juce)) skip('plug-ins', 'no JUCE source (set NOTE_JUCE_SOURCE)');
else step('plug-ins', 'bash', ['scripts/build-instruments.sh', '--with-tests']);

console.log('');
console.table(rows);
const failed = rows.filter(r => r.result.startsWith('FAIL'));
console.log(failed.length ? `${failed.length} step(s) failed · ${since(started)}` : `PASS full check · ${since(started)}`);
process.exit(failed.length ? 1 : 0);
