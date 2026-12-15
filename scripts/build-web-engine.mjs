import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
import {rustTarget} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const cargoBin = path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'bin');
const env = {...process.env, CARGO_TARGET_DIR: rustTarget, CARGO_INCREMENTAL: '0', PATH: cargoBin + path.delimiter + (process.env.PATH || '')};
const target = 'wasm32-unknown-unknown';
const targetDir = path.join(rustTarget, target, 'web');

function buildLibrary(manifest, type, extra = []) {
  execFileSync('cargo', ['rustc', '--manifest-path', manifest, '--profile', 'web', '--lib', '--target', target,
    '--crate-type', type, '--locked', ...extra], {cwd: root, env, stdio: 'inherit'});
}

function standaloneWasm(file) {
  const bytes = fs.readFileSync(file);
  const module = new WebAssembly.Module(bytes);
  if (WebAssembly.Module.imports(module).length) throw Error(path.basename(file) + ' must have no imports');
  return bytes;
}

export function buildWebEngine({portable = false} = {}) {
  const flags = ['-C', 'target-feature=+simd128'];
  if (portable) {
    // Panic messages in the distributed toolkit would otherwise include the
    // builder's checkout and Cargo registry paths, even in a stripped build.
    const cargo = process.env.CARGO_HOME || path.join(os.homedir(), '.cargo');
    flags.push('--remap-path-prefix=' + os.homedir() + '=/home',
      '--remap-path-prefix=' + path.resolve(cargo) + '=/cargo',
      '--remap-path-prefix=' + path.resolve(root) + '=/note');
  }
  buildLibrary('rust/browser-audio/Cargo.toml', 'cdylib',
    ['--features', 'desktop', '--config', 'target.wasm32-unknown-unknown.rustflags=' + JSON.stringify(flags)]);
  return standaloneWasm(path.join(targetDir, 'note_browser_audio.wasm'));
}

export function buildSongFile() {
  // The codec uses the portable core as a library. A cdylib exports the core's
  // whole browser ABI too. Link the four codec exports using Rust's own linker.
  buildLibrary('rust/note-file/Cargo.toml', 'staticlib');
  const rustInfo = field => execFileSync('rustc', ['--print', field], {cwd: root, env, encoding: 'utf8'}).trim();
  const linker = path.join(rustInfo('sysroot'), 'lib', 'rustlib', rustInfo('host-tuple'), 'bin', process.platform === 'win32' ? 'rust-lld.exe' : 'rust-lld');
  const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'note-song-file-'));
  try {
    const binary = path.join(temporary, 'note_song_file.wasm');
    const exports = ['input', 'run', 'output', 'length'].map(name => '--export=note_file_' + name);
    execFileSync(linker, ['-flavor', 'wasm', '--no-entry', '--gc-sections', '--strip-all', '--stack-first',
      '-z', 'stack-size=2097152', '--max-memory=536870912', ...exports, '-o', binary, path.join(targetDir, 'libnote_file.a')],
      {cwd: root, env, stdio: 'inherit'});
    return standaloneWasm(binary);
  } finally {
    fs.rmSync(temporary, {recursive: true, force: true});
  }
}
