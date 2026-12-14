#!/usr/bin/env node
/* The full check (npm run test:full): every kept test that needs no browser and no window, each run once. Long (the
   Rust audio crates render a lot); run it before merging a branch, or overnight. Nothing plays aloud, nothing opens.

   1. every node test in tests/ (scripts/test.mjs --slow: Cumulus's two-hour run included), the native bridge's
      adapters (tests/desktop/*.mjs) and the web host's song control and save rules (tests/web/web-control.mjs, web-save);
   2. the sound against tests/fixtures/render-hashes.txt;
   3. `cargo test` of every crate, each once (the audio crates' test builds are optimised in their Cargo.toml).

   It goes on past a failing step and lists every failure at the end (exit 1 if any).
     node scripts/test-full.mjs [--only <word>[,<word>]]   only the steps whose name contains a word */
import {spawnSync} from 'node:child_process';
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
function step(name, command, args) {
  if (only && !only.some(w => name.includes(w))) return;
  const t = performance.now();
  console.log('\n== ' + name);
  const r = spawnSync(command, args, {cwd: root, env, stdio: 'inherit'});
  rows.push({step: name, result: r.status === 0 ? 'pass' : 'FAIL (' + (r.status ?? r.signal) + ')', time: since(t)});
}

// ===== 1. Node. scripts/test.mjs builds the page and note_core.wasm first.
step('node: tests/*', process.execPath, ['scripts/test.mjs', '--slow']);
for (const f of ['bridge', 'loop-load']) step('node: tests/desktop/' + f, process.execPath, ['tests/desktop/' + f + '.mjs']);
// The web engine as the play build makes it (rust/browser-audio, feature desktop, simd128): cached after a play build.
step('web engine build', 'cargo', ['rustc', '--manifest-path', 'rust/browser-audio/Cargo.toml', '--profile', 'web', '--lib', '--target',
  'wasm32-unknown-unknown', '--crate-type', 'cdylib', '--features', 'desktop', '--locked', '--config',
  'target.wasm32-unknown-unknown.rustflags=["-C","target-feature=+simd128"]']);
step('node: tests/web/web-control', process.execPath, ['tests/web/web-control.mjs', 'assets/wasm/note_core.wasm',
  path.join(rustTarget, 'wasm32-unknown-unknown/web/note_browser_audio.wasm')]);
step('node: tests/web/web-save', process.execPath, ['tests/web/web-save.mjs']);

// ===== 2. The sound.
step('sound unchanged', process.execPath, ['scripts/sound-hashes.mjs']);

// ===== 3. Every crate's tests, once.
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
  ['desktop app (src-tauri)', 'src-tauri/Cargo.toml'],
]) step('cargo: ' + name, 'cargo', ['test', '--locked', '--manifest-path', manifest, ...extra]);

console.log('');
console.table(rows);
const failed = rows.filter(r => r.result !== 'pass');
console.log(failed.length ? `${failed.length} step(s) failed · ${since(started)}` : `PASS full check · ${since(started)}`);
process.exit(failed.length ? 1 : 0);
