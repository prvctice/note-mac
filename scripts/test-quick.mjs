#!/usr/bin/env node
/* The quick check (npm test): run it on every build. No browser, no window, nothing plays aloud. About five minutes once
   the Rust builds are warm (one shared CARGO_TARGET_DIR); much longer the first time.

   It proves:
   1. the page's side: every Node test (scripts/test.mjs, which builds the page and the WASM first);
   2. the sound is unchanged: every shipped sound against tests/fixtures/render-hashes.txt (scripts/sound-hashes.mjs);
   3. songs: the song format, looper and timeline (note-core), and note-file;
   4. the engine (Rust, optimised test builds): instrument goldens and the schema, no allocation on the audio thread,
      record and overdub, devices, the instrument library, bounce/export, MIDI export, notes on time, the piano callback,
      audio input;
   5. the desktop session: songs folder, saving, damaged files, crash recovery.

   Left to `npm run test:full`: every other Rust test, the slow Node tests, the interface in a browser, the web engine,
   the toolkit and the plug-ins. They take far longer than a build-by-build check can.

   Every step runs; the failures are listed at the end and the exit code is 1.
     node scripts/test-quick.mjs          everything above
     node scripts/test-quick.mjs --node   step 1 only
     node scripts/test-quick.mjs --part page     steps 1, 3 and 5 (CI runs the two parts side by side)
     node scripts/test-quick.mjs --part engine   steps 2 and 4 */
import {spawnSync} from 'node:child_process';
import {homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const env = {...process.env, CARGO_TARGET_DIR: rustTarget, CARGO_INCREMENTAL: '0',
  PATH: path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin') + path.delimiter + (process.env.PATH || '')};
const started = performance.now(), times = [], failed = [];
const since = t => ((performance.now() - t) / 1000).toFixed(1) + ' s';
function step(name, command, args) {
  const t = performance.now();
  console.log('\n== ' + name);
  const r = spawnSync(command, args, {cwd: root, env, stdio: 'inherit'});
  times.push([name, since(t)]);
  if (r.status !== 0) failed.push(`${name} (exit ${r.status ?? r.signal})`);
}
const cargo = (manifest, ...args) => ['test', '--locked', '--no-fail-fast', '--manifest-path', manifest, ...args];

const at = process.argv.indexOf('--part'), part = at >= 0 ? process.argv[at + 1] : null;
if (part && !['page', 'engine'].includes(part)) { console.error('--part is page or engine'); process.exit(2); }
const nodeOnly = process.argv.includes('--node');
const page = part !== 'engine', engine = part !== 'page' && !nodeOnly;

if (page) step('the page\'s side: Node tests', process.execPath, ['scripts/test.mjs']);
if (engine) step('sound unchanged (tests/fixtures/render-hashes.txt)', process.execPath, ['scripts/sound-hashes.mjs']);
if (page && !nodeOnly) {
  step('song format, looper, timeline (note-core)', 'cargo', cargo('rust/Cargo.toml'));
  step('NOTE files (note-file)', 'cargo', cargo('rust/note-file/Cargo.toml'));
}
if (engine) {
  step('instrument goldens and the audio thread (note-dsp)', 'cargo', cargo('rust/dsp/Cargo.toml', '--test', 'organ_render_golden',
    '--test', 'resonator_piano_golden', '--test', 'rhodes_ice_render_golden', '--test', 'piano_render_golden', '--test', 'no_alloc',
    '--test', 'resonator_piano_no_alloc'));
  step('automation across the loop seam (note-dsp)', 'cargo', cargo('rust/dsp/Cargo.toml', '--lib', 'volume_wraps_'));
  step('stock instruments live, the schema and the audio thread (note-instrument)', 'cargo', cargo('rust/instrument/Cargo.toml',
    '--test', 'golden_live', '--test', 'no_alloc_live', '--test', 'schema', '--test', 'chain_schema'));
  step('recording, mixing, devices, library, bounce and export (native engine)', 'cargo', cargo('rust/native-audio/Cargo.toml', '--lib', '--',
    'control::', 'device::', 'library::', 'bounce', 'middle_fades_'));
  step('MIDI export, notes on time, parallel tracks, piano callback, audio input (native engine)', 'cargo', cargo('rust/native-audio/Cargo.toml',
    '--test', 'midi_export', '--test', 'live_arrival', '--test', 'parallel_tracks', '--test', 'piano_callback', '--test', 'audio_input_no_alloc'));
}
if (page && !nodeOnly) {
  step('the desktop session: songs, saving, recovery (native window)', 'cargo', cargo('rust/native-window/Cargo.toml'));
}

console.log('\nQuick check times:');
for (const [name, time] of times) console.log('  ' + time.padStart(8) + '  ' + name);
if (failed.length) {
  console.log(`\nFAIL ${failed.length} step(s) · ${since(started)}`);
  for (const name of failed) console.log('  ' + name);
  process.exit(1);
}
console.log('\nPASS quick check · ' + since(started));
