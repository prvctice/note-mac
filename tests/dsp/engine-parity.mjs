#!/usr/bin/env node
// The WebAssembly side of the engine parity probe (docs/web/ENGINE-PARITY.md).
// Loads rust/engine-parity built for wasm32-unknown-unknown and renders
// render_hashes' 152 cases in it. Nothing is played.
//
//   node tests/dsp/engine-parity.mjs <probe.wasm>
//     prints render_hashes' lines, as rendered in WebAssembly
//   node tests/dsp/engine-parity.mjs <probe.wasm> check <parity-native binary>
//     the pinned bound: every case (render_hashes' 152 and the wide ones) renders in both
//     builds, and where WebAssembly's samples differ from the native build's the difference
//     peaks at most BOUND_DBFS. Fails when a case gets worse; reports the identical count.
//   node tests/dsp/engine-parity.mjs <probe.wasm> wide
//     those and the wide cases (from 153: each stock instrument's range and control corners)
//   node tests/dsp/engine-parity.mjs <probe.wasm> compare <native dump dir> [cases]
//     each case against the native samples (parity-native dump <dir>): identical, or
//     the difference's peak and RMS in dB full scale and the time it first differs
//   node tests/dsp/engine-parity.mjs <probe.wasm> spec <case> <specs...>
//     the case changed by each spec (note_engine_parity::variant_spec): `<case> <spec> <line>`
//   node tests/dsp/engine-parity.mjs <probe.wasm> variants <case numbers...>
//     each case's bisect steps (note_engine_parity::variant): `<case> <step> <line>`
import {spawnSync} from 'node:child_process';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

import {writePianoBank} from '../fixtures/piano-bank.mjs';
const RATE = 48000;
/// The pinned bound (docs/web/ENGINE-PARITY.md): measured worst -135.0 dBFS (2026-11-18).
export const BOUND_DBFS = -130;

let fixtureDirectory;
function sampleDirectory() {
  if (process.env.NOTE_PIANO_ASSETS) return path.resolve(process.env.NOTE_PIANO_ASSETS);
  if (!fixtureDirectory) {
    fixtureDirectory = mkdtempSync(path.join(tmpdir(), 'note-parity-bank-'));
    process.once('exit', () => rmSync(fixtureDirectory, {recursive: true, force: true}));
    writePianoBank(fixtureDirectory);
  }
  return fixtureDirectory;
}

export async function loadProbe(file, samples = sampleDirectory()) {
  let memory;
  const text = (ptr, len) => new TextDecoder().decode(new Uint8Array(memory.buffer, ptr, len));
  const env = {
    note_parity_file_len(ptr, len) {
      try { return readFileSync(path.join(samples, text(ptr, len))).length; } catch { return -1; }
    },
    note_parity_file_read(ptr, len, into) {
      const bytes = readFileSync(path.join(samples, text(ptr, len)));
      new Uint8Array(memory.buffer, into, bytes.length).set(bytes);
    },
  };
  const {instance} = await WebAssembly.instantiate(readFileSync(file), {env});
  const x = instance.exports;
  memory = x.memory;
  const out = () => new Uint8Array(memory.buffer, x.note_parity_out(), x.note_parity_out_len()).slice();
  return {
    cases: x.note_parity_cases(),
    variants: x.note_parity_variants(),
    render(index, step = 0) {
      if (x.note_parity_render(index, step) !== 0) return null;
      return new TextDecoder().decode(out());
    },
    renderSpec(index, spec) {
      const bytes = new TextEncoder().encode(spec);
      new Uint8Array(memory.buffer, x.note_parity_in(bytes.length), bytes.length).set(bytes);
      if (x.note_parity_render_spec(index) !== 0) return '(spec does not apply)';
      return new TextDecoder().decode(out());
    },
    math: {
      count: x.note_parity_math_count(),
      name(i) { x.note_parity_math_name(i); return new TextDecoder().decode(out()); },
      values(i) { x.note_parity_math(i); const b = out(); return new BigUint64Array(b.buffer.slice(b.byteOffset, b.byteOffset + b.length)); },
    },
    samples() {
      x.note_parity_samples();
      const bytes = out();
      return new Float32Array(bytes.buffer, bytes.byteOffset, bytes.length / 4);
    },
  };
}

const db = x => (x > 0 ? 20 * Math.log10(x) : -Infinity);
/// Native against WebAssembly, both left-then-right planes.
export function nullTest(a, b) {
  if (a.length !== b.length) return {lengths: [a.length, b.length]};
  let peak = 0, diffPeak = 0, sum = 0, first = -1, differing = 0;
  for (let i = 0; i < a.length; i++) {
    peak = Math.max(peak, Math.abs(a[i]));
    const d = a[i] - b[i];
    if (d !== 0 || Object.is(a[i], -0) !== Object.is(b[i], -0)) {
      differing++;
      if (first < 0 || (i % (a.length / 2)) < first) first = i % (a.length / 2);
    }
    diffPeak = Math.max(diffPeak, Math.abs(d));
    sum += d * d;
  }
  return {
    identical: differing === 0,
    differing,
    peakDb: db(peak),
    diffPeakDb: db(diffPeak),
    diffRmsDb: db(Math.sqrt(sum / a.length)),
    relativeDb: db(diffPeak) - db(peak),
    firstSeconds: first < 0 ? null : first / RATE,
  };
}

async function main(samples) {
  const [file, mode, ...rest] = process.argv.slice(2);
  if (!file) throw Error('usage: engine-parity.mjs <probe.wasm> [compare <dir> | variants <cases...>]');
  const probe = await loadProbe(file, samples);
  if (!mode || mode === 'wide') {
    // render_hashes' 152 cases; `wide` adds the stock instruments' range and corner cases.
    for (let i = 0; i < (mode ? probe.cases : 152); i++) console.log(probe.render(i));
  } else if (mode === 'check') {
    const [native] = rest;
    const run = args => {
      const r = spawnSync(native, args, {encoding: 'utf8', maxBuffer: 1 << 26, env: {...process.env, NOTE_PIANO_ASSETS: samples}});
      if (r.status !== 0) throw Error('parity-native ' + args.join(' ') + ' failed: ' + r.stderr);
      return r.stdout.trim().split('\n');
    };
    const nativeLines = run(['wide']);
    if (nativeLines.length !== probe.cases) throw Error(`native has ${nativeLines.length} cases, WebAssembly ${probe.cases}`);
    const scratch = mkdtempSync(path.join(tmpdir(), 'note-engine-parity-'));
    let identical = 0, worst = -Infinity, worstName = '';
    const failures = [];
    try {
      for (let i = 0; i < probe.cases; i++) {
        const line = probe.render(i);
        if (/ error /.test(nativeLines[i]) || / error /.test(line)) {
          if (line !== nativeLines[i]) failures.push(`case ${i + 1}: native "${nativeLines[i]}", WebAssembly "${line}"`);
          else identical++;
          continue;
        }
        if (line === nativeLines[i]) { identical++; continue; }
        const file = path.join(scratch, 'case.f32');
        run(['case', String(i + 1), '0', file]);
        const raw = readFileSync(file);
        rmSync(file);
        const result = nullTest(new Float32Array(raw.buffer, raw.byteOffset, raw.length / 4), probe.samples());
        const name = line.slice(0, 48).trim();
        console.log(JSON.stringify({case: i + 1, name, ...result}));
        if (result.lengths || !(result.diffPeakDb <= BOUND_DBFS)) failures.push(`case ${i + 1} ${name}: difference peak ${result.diffPeakDb} dBFS exceeds ${BOUND_DBFS}`);
        if (result.diffPeakDb > worst) { worst = result.diffPeakDb; worstName = name; }
      }
    } finally { rmSync(scratch, {recursive: true, force: true}); }
    console.log(`engine parity: ${identical} of ${probe.cases} cases bit-identical in WebAssembly` +
      (worst > -Infinity ? `; worst difference ${worst.toFixed(1)} dBFS (${worstName}); bound ${BOUND_DBFS} dBFS` : ''));
    if (failures.length) throw Error('engine parity failed:\n' + failures.join('\n'));
  } else if (mode === 'compare') {
    const [dir, ...which] = rest;
    const list = which.length ? which.map(Number) : Array.from({length: probe.cases}, (_, i) => i + 1);
    for (const n of list) {
      const line = probe.render(n - 1);
      const name = line.slice(0, 48).trim();
      if (/ error /.test(line)) { console.log(JSON.stringify({case: n, name, error: true})); continue; }
      const wasm = probe.samples();
      const raw = readFileSync(path.join(dir, String(n).padStart(3, '0') + '.f32'));
      const native = new Float32Array(raw.buffer, raw.byteOffset, raw.length / 4);
      console.log(JSON.stringify({case: n, name, ...nullTest(native, wasm)}));
    }
  } else if (mode === 'math') {
    // Functions whose bits differ from the native build's, how often and by how many ulps.
    const [dir] = rest;
    for (let i = 0; i < probe.math.count; i++) {
      const name = probe.math.name(i);
      const wasm = probe.math.values(i);
      const raw = readFileSync(path.join(dir, name + '.u64'));
      const native = new BigUint64Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length));
      let differ = 0, worst = 0n;
      for (let k = 0; k < native.length; k++) {
        if (native[k] !== wasm[k]) {
          differ++;
          const d = native[k] > wasm[k] ? native[k] - wasm[k] : wasm[k] - native[k];
          if (d > worst) worst = d;
        }
      }
      console.log(JSON.stringify({function: name, inputs: native.length, differ, worstUlps: Number(worst)}));
    }
  } else if (mode === 'spec') {
    const [n, ...specs] = rest;
    for (const spec of specs) console.log(n + ' ' + spec + ' ' + probe.renderSpec(Number(n) - 1, spec));
  } else if (mode === 'variants') {
    for (const n of rest.map(Number)) {
      for (let step = 0; step < probe.variants; step++) console.log(n + ' ' + step + ' ' + probe.render(n - 1, step));
    }
  } else throw Error('unknown mode ' + mode);
}
if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  await main(sampleDirectory());
}
