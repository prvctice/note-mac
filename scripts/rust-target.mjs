// Compiler artifacts are disposable and local to this checkout. Keep them off
// removable source volumes: repeated Cargo builds here produced zeroed WASM
// artifacts on the external exFAT checkout. CARGO_TARGET_DIR remains an override.
import {createHash} from 'node:crypto';
import {homedir, tmpdir} from 'node:os';
import {existsSync} from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

// A rustup install usually has a local proxy. Homebrew and CI can provide
// Cargo on PATH without installing that proxy in the user's Cargo home.
const program = process.platform === 'win32' ? 'cargo.exe' : 'cargo';
const proxy = path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin', program);
export const cargo = existsSync(proxy) ? proxy : program;

const root = fileURLToPath(new URL('../', import.meta.url));
export const rustTarget = process.env.CARGO_TARGET_DIR
  ? path.resolve(root, process.env.CARGO_TARGET_DIR)
  // Keep the existing populated directory. All crates now share this cache;
  // independent DSP/audio/window targets duplicated compiler dependencies.
  : path.join(tmpdir(), 'note-rust', createHash('sha256').update(root).digest('hex').slice(0, 16), 'native-window');
export const dspTarget = rustTarget;
export const dspExecutable = path.join(dspTarget, 'release', 'note-glass-render' + (process.platform === 'win32' ? '.exe' : ''));
export const dspClickExecutable = path.join(dspTarget, 'release', 'note-click-render' + (process.platform === 'win32' ? '.exe' : ''));
export const nativeAudioTarget = rustTarget;
export const nativeAudioExecutable = path.join(nativeAudioTarget, 'release', 'note-native-audio' + (process.platform === 'win32' ? '.exe' : ''));
export const nativeWindowTarget = rustTarget;
export const nativeWindowExecutable = path.join(nativeWindowTarget, 'release', 'note-native-window' + (process.platform === 'win32' ? '.exe' : ''));
