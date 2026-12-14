#!/usr/bin/env node
// Verify the production renderer on both targets without a device or app launch.
import {spawnSync} from 'node:child_process';
import {mkdirSync, mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';
import {homedir, tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {rustTarget} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const keep = !!process.env.NOTE_RENDER_HOST_ARTIFACTS;
const out = keep ? path.resolve(root, process.env.NOTE_RENDER_HOST_ARTIFACTS)
  : mkdtempSync(path.join(tmpdir(), 'note-render-host-'));
mkdirSync(out, {recursive: true});
const env = {...process.env, CARGO_TARGET_DIR: rustTarget, CARGO_INCREMENTAL: '0',
  PATH: path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin')
    + path.delimiter + (process.env.PATH || '')};
const cargo = process.platform === 'win32' ? 'cargo.exe' : 'cargo';
const manifest = ['--manifest-path', 'rust/audio-render/Cargo.toml'];
function run(command, args) {
  const result = spawnSync(command, args, {cwd: root, env, stdio: 'inherit'});
  if (result.status !== 0) throw Error(result.error?.message || command + ' failed');
}
let success = false;
try {
  const reference = path.join(root, 'tests/reference/native-render-original');
  for (const file of JSON.parse(readFileSync(path.join(reference, 'manifest.json'))).files) {
    const hash = createHash('sha256').update(readFileSync(path.join(reference, file.reference))).digest('hex');
    assert.equal(hash, file.adaptedSha256, 'Frozen renderer reference changed: ' + file.reference);
  }
  run(cargo, ['fmt', ...manifest, '--check']);
  run(cargo, ['test', ...manifest, '--all-targets', '--features', 'probe', '--locked']);
  run(cargo, ['clippy', ...manifest, '--all-targets', '--features', 'probe', '--locked', '--', '-D', 'warnings']);
  run(cargo, ['test', '--manifest-path', 'rust/native-audio/Cargo.toml', '--locked',
    '--lib', 'render::tests::extraction_preserves']);
  run(cargo, ['build', ...manifest, '--release', '--features', 'probe', '--example', 'render-probe', '--locked']);
  run(cargo, ['rustc', ...manifest, '--release', '--features', 'probe', '--lib',
    '--target', 'wasm32-unknown-unknown', '--crate-type', 'cdylib', '--locked']);
  run(process.execPath, ['tests/dsp/render-host-compare.mjs', path.join(out, 'comparison')]);
  success = true;
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  if (!keep && success) rmSync(out, {recursive: true, force: true});
  else if (!keep) console.error('Failed renderer evidence retained at ' + out);
}
