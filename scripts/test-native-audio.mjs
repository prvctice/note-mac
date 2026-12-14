#!/usr/bin/env node
// Compile/check the native device host without opening a device or playing sound.
import {homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
import {nativeAudioTarget, nativeAudioExecutable} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const cargoBin = path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin');
const env = {...process.env, CARGO_TARGET_DIR: nativeAudioTarget, CARGO_INCREMENTAL: '0',
  PATH: cargoBin + path.delimiter + (process.env.PATH || '')};
const cargo = process.platform === 'win32' ? 'cargo.exe' : 'cargo';
const manifest = ['--manifest-path', 'rust/native-audio/Cargo.toml'];
const shared = ['--manifest-path', 'rust/audio-render/Cargo.toml'];
// The MP3 add-on (rust/note-mp3: LAME behind a C ABI, a dylib NOTE loads at run time): checked and built first, so the
// bounce's MP3 tests encode through the real library (NOTE_MP3_DYLIB; NOTE_MP3_REQUIRED fails them if it is absent).
const mp3 = ['--manifest-path', 'rust/note-mp3/Cargo.toml'];
env.NOTE_MP3_DYLIB = path.join(nativeAudioTarget, 'release', 'libnote_mp3.dylib');
env.NOTE_MP3_REQUIRED = '1';
for (const args of [
  ['fmt', ...mp3, '--check'],
  ['test', ...mp3, '--locked'],
  ['clippy', ...mp3, '--all-targets', '--locked', '--', '-D', 'warnings'],
  ['build', ...mp3, '--release', '--locked'],
  ['fmt', ...shared, '--check'],
  ['test', ...shared, '--locked'],
  ['clippy', ...shared, '--all-targets', '--locked', '--', '-D', 'warnings'],
  ['fmt', ...manifest, '--check'],
  ['test', ...manifest, '--locked'],
  ['clippy', ...manifest, '--all-targets', '--locked', '--', '-D', 'warnings'],
  ['build', ...manifest, '--release', '--locked'],
]) {
  const result = spawnSync(cargo, args, {cwd: root, env, stdio: 'inherit'});
  if (result.status !== 0) {
    console.error(result.error?.message || 'Native audio check failed.');
    process.exit(result.status || 1);
  }
}
console.log('Verified native audio executable: ' + nativeAudioExecutable);
console.log('No audio device opened. See rust/native-audio/README.md for explicit device checks.');
