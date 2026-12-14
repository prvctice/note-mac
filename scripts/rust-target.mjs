// Compiler artifacts are disposable and local to this checkout. Keep them off
// removable source volumes: repeated Cargo builds here produced zeroed WASM
// artifacts on the external exFAT checkout. CARGO_TARGET_DIR remains an override.
import {createHash} from 'node:crypto';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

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
