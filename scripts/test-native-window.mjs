#!/usr/bin/env node
// Compile/check the native window without opening a window or audio device.
import {homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
import {nativeWindowTarget, nativeWindowExecutable} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const cargoBin = path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin');
const env = {...process.env, CARGO_TARGET_DIR: nativeWindowTarget, CARGO_INCREMENTAL: '0',
  PATH: cargoBin + path.delimiter + (process.env.PATH || '')};
const cargo = process.platform === 'win32' ? 'cargo.exe' : 'cargo';
const assets = spawnSync(process.execPath, ['--experimental-strip-types', 'scripts/test-native-ui-assets.mjs'], {cwd: root, env, stdio: 'inherit'});
if (assets.status !== 0) process.exit(assets.status || 1);
const manifest = ['--manifest-path', 'rust/native-window/Cargo.toml'];
for (const args of [
  ['fmt', ...manifest, '--check'],
  ['test', ...manifest, '--locked'],
  ['clippy', ...manifest, '--all-targets', '--locked', '--', '-D', 'warnings'],
  ['build', ...manifest, '--release', '--locked'],
]) {
  const result = spawnSync(cargo, args, {cwd: root, env, stdio: 'inherit'});
  if (result.status !== 0) {
    console.error(result.error?.message || 'Native window check failed.');
    process.exit(result.status || 1);
  }
}
console.log('Verified native window executable: ' + nativeWindowExecutable);
console.log('No window or audio device opened. See rust/native-window/README.md for explicit live checks.');
