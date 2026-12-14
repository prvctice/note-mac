#!/usr/bin/env node
// Build the portable Rust music core for the browser; no bundler or server runtime is required.
import {existsSync, mkdirSync, copyFileSync, readFileSync, writeFileSync} from 'node:fs';
import {homedir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
import {rustTarget} from './rust-target.mjs';
import {buildSongFile,buildWebEngine} from './build-web-engine.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const rust = path.join(root, 'rust');
const cargoBin = path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin');
const env = {...process.env, CARGO_TARGET_DIR: rustTarget, CARGO_INCREMENTAL: '0', PATH: cargoBin + path.delimiter + (process.env.PATH || '')};
const cargo = process.platform === 'win32' ? 'cargo.exe' : 'cargo';
function run(command, args, cwd = root) {
  const result = spawnSync(command, args, {cwd, env, stdio: 'inherit'});
  if (result.error) {
    console.error('Could not start ' + command + ': ' + result.error.message);
    console.error('Install Rust from https://rust-lang.org/tools/install/ and run: rustup target add wasm32-unknown-unknown');
  }
  if (result.status !== 0) process.exit(result.status || 1);
}

const typeScript = process.argv.find(arg => arg.startsWith('--typescript='))?.slice(13);
run(process.execPath, ['scripts/build-ts.mjs', ...(typeScript ? ['--typescript', typeScript] : [])]);
if (process.argv.includes('--test')) {
  run(cargo, ['test', '--locked'], rust);
  run(cargo, ['test', '--package', 'note-visuals', '--locked'], rust);
}
run(cargo, ['rustc', '--lib', '--crate-type', 'cdylib', '--locked', '--release', '--target', 'wasm32-unknown-unknown'], rust);
const binary = path.join(rustTarget, 'wasm32-unknown-unknown/release/note_core.wasm');
if (!existsSync(binary)) throw Error('Rust did not produce note_core.wasm');
const bytes = readFileSync(binary);
if (!WebAssembly.validate(bytes)) throw Error('Rust output is not a valid WebAssembly module');
const imports = WebAssembly.Module.imports(new WebAssembly.Module(bytes));
if (imports.length) throw Error('The portable core must have no browser or system imports: ' + JSON.stringify(imports));
const out = path.join(root, 'assets/wasm');
mkdirSync(out, {recursive: true});
copyFileSync(binary, path.join(out, 'note_core.wasm'));
console.log('Rust browser core: ' + bytes.length + ' bytes → assets/wasm/note_core.wasm');

// A development checkout plays through the same instrument engine as the Play release.
if (!process.argv.includes('--core-only')) {
  writeFileSync(path.join(out, 'note_engine.wasm'), buildWebEngine());
  writeFileSync(path.join(out, 'note_song_file.wasm'), buildSongFile());
}
