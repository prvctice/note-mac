#!/usr/bin/env node
// Verify the shared sample renderer separately from the website/control systems.
import {homedir, tmpdir} from 'node:os';
import {mkdtempSync, rmSync} from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
import {dspTarget, dspExecutable, dspClickExecutable} from './rust-target.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const cargoBin = path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin');
const keep = !!process.env.NOTE_DSP_ARTIFACTS;
const artifacts = keep ? path.resolve(root, process.env.NOTE_DSP_ARTIFACTS) : mkdtempSync(path.join(tmpdir(), 'note-dsp-'));
// Release proofs retain bitcode for LTO. DSP uses a normal hashed native rlib;
// the browser build explicitly requests cdylib so desktop builds cannot replace it.
const dspFlags=[process.env.RUSTFLAGS,'-C embed-bitcode=yes'].filter(Boolean).join(' ');
const env = {...process.env, RUSTFLAGS:dspFlags, CARGO_TARGET_DIR: dspTarget, CARGO_INCREMENTAL: '0', NOTE_DSP_BINARY: dspExecutable,
  NOTE_DSP_ARTIFACTS: artifacts, NOTE_DSP_REFERENCE_ARTIFACTS: artifacts,
  NOTE_DSP_WORKLET_ARTIFACTS: path.join(artifacts, 'worklet'),
  NOTE_DSP_MODAL_ARTIFACTS: path.join(artifacts, 'modal'),
  NOTE_WAVE_ARTIFACTS: path.join(artifacts, 'waveform'),
  NOTE_BIQUAD_ARTIFACTS: path.join(artifacts, 'biquad'),
  NOTE_SHAPER_ARTIFACTS: path.join(artifacts, 'waveshaper'),
  NOTE_ORGAN_CABINET_ARTIFACTS: path.join(artifacts, 'organ-cabinet'),
  NOTE_SAMPLE_RATES: process.env.NOTE_SAMPLE_RATES || '8000,22050,44100,48000,96000,192000',
  NOTE_PIANO_RATES: process.env.NOTE_PIANO_RATES || '8000,22050,44100,48000,96000,192000',
  NOTE_DSP_SUITE_ARTIFACTS: path.join(artifacts, 'suite'),
  NOTE_DSP_WASM: path.join(dspTarget, 'wasm32-unknown-unknown/release/note_dsp.wasm'),
  NOTE_CLICK_BINARY: dspClickExecutable,
  NOTE_CLICK_WASM: path.join(dspTarget, 'wasm32-unknown-unknown/release/note_dsp.wasm'),
  NOTE_CLICK_ARTIFACTS: path.join(artifacts, 'click'),
  PATH: cargoBin + path.delimiter + (process.env.PATH || '')};
const cargo = process.platform === 'win32' ? 'cargo.exe' : 'cargo';
function run(command, args) {
  const result = spawnSync(command, args, {cwd: root, env, stdio: 'inherit'});
  if (result.status !== 0) throw Object.assign(new Error(result.error?.message || command + ' failed'), {status: result.status || 1});
}
const manifest = ['--manifest-path', 'rust/dsp/Cargo.toml'];
let success=false;
try {
  if (!process.argv.includes('--no-format')) run(cargo, ['fmt', ...manifest, '--check']);
  run(cargo, ['test', ...manifest, '--locked']);
  run(cargo, ['clippy', ...manifest, '--all-targets', '--locked', '--', '-D', 'warnings']);
  run(cargo, ['build', ...manifest, '--features', 'reference', '--release', '--locked', '--bins']);
  run(cargo, ['build', ...manifest, '--features', 'reference', '--release', '--locked', '--example', 'mixer-render']);
  run(cargo, ['build', ...manifest, '--features', 'reference', '--release', '--locked', '--example', 'wave-render']);
  run(cargo, ['build', ...manifest, '--features', 'reference', '--release', '--locked', '--example', 'biquad-render']);
  run(cargo, ['build', ...manifest, '--features', 'reference', '--release', '--locked', '--example', 'waveshaper-render']);
  run(cargo, ['build', ...manifest, '--features', 'reference', '--release', '--locked', '--example', 'organ-cabinet-render']);
  run(cargo, ['build', ...manifest, '--features', 'reference', '--release', '--locked', '--example', 'sample-source-render']);
  run(cargo, ['build', ...manifest, '--features', 'reference', '--release', '--locked', '--example', 'meter-render']);
  run(cargo, ['rustc', ...manifest, '--features', 'reference', '--release', '--locked', '--target', 'wasm32-unknown-unknown', '--lib', '--crate-type', 'cdylib']);
  console.log('Native DSP executable: ' + dspExecutable);
  run(process.execPath, ['tests/dsp/voice-control.mjs']);
  run(process.execPath, ['tests/dsp/glass-compare.mjs']);
  run(process.execPath, ['tests/dsp/click-compare.mjs']);
  run(process.execPath, ['tests/dsp/modal-compare.mjs']);
  run(process.execPath, ['tests/dsp/waveform-compare.mjs']);
  run(process.execPath, ['tests/dsp/biquad-compare.mjs']);
  run(process.execPath, ['tests/dsp/waveshaper-compare.mjs']);
  run(process.execPath, ['tests/dsp/output-guard-compare.mjs', path.join(artifacts, 'output-guard')]);
  run(process.execPath, ['tests/dsp/organ-cabinet-compare.mjs']);
  run(process.execPath, ['tests/dsp/sample-source-compare.mjs', path.join(artifacts, 'sample-source')]);
  run(process.execPath, ['tests/dsp/piano-compare.mjs', path.join(artifacts, 'piano')]);
  run(process.execPath, ['tests/dsp/mixer-compare.mjs', path.join(artifacts, 'mixer')]);
  run(process.execPath, ['tests/dsp/meter-compare.mjs', path.join(artifacts, 'meter')]);
  success=true;
} catch (error) {
  console.error(error.message); process.exitCode = error.status || 1;
} finally {
  if (!keep&&success) rmSync(artifacts, {recursive: true, force: true});
  else if(!keep)console.error('Failed DSP evidence retained at '+artifacts);
}
