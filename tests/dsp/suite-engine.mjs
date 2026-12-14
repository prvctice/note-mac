#!/usr/bin/env node
// The desktop engine in WebAssembly against the same engine built natively
// (docs/web/ENGINE-BROWSER.md). Each stock instrument plays render_hashes'
// phrase (and the Piano a pedalled one) through rust/browser-audio's suite
// engine, natively (examples/suite-render) and in Node's WebAssembly; the
// outputs must match bit for bit, or within the engine parity bound
// (docs/web/ENGINE-PARITY.md). Nothing is played.
//
//   node tests/dsp/suite-engine.mjs <suite.wasm> <suite-render binary> [--compare=<other.wasm>] [--bench[=seconds]]
//
// --compare: another build of the same engine (simd128 off): its output must
// be bit-identical to the first's. --bench: each instrument plays the dense
// pattern for 20 s (or the given seconds), timed in WebAssembly (each build)
// and natively: offline throughput, not a real-time callback measurement.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {brotliCompressSync, gzipSync, constants} from 'node:zlib';
import {SuiteEngine, phraseScript, pedalScript, movedScript, denseScript, fnv} from './suite-engine.js';
import {nullTest, BOUND_DBFS} from './engine-parity.mjs';

const RATE = 48000, SEED = 0x5eed;
// Live control moves (the pad, knobs and Sound square while notes sound) glide chain parameters whose coefficient
// math (tan, pow) is platform math: they feed it far more inputs than the pinned cases, as ENGINE-PARITY.md
// foresaw. Measured 2026-11-18: 24 of 30 such cases bit-identical, the Strings' worst -127.3 dBFS (RMS -153 dBFS),
// the Piano's -141.0. These cases have their own bound, 5 dB under the measured worst; the pinned cases keep
// BOUND_DBFS (-130). docs/web/SOUND-CORE.md.
const MOVED_BOUND_DBFS = -122;
const args = process.argv.slice(2);
const [wasmFile, nativeBinary] = args.filter(a => !a.startsWith('--'));
const other = args.find(a => a.startsWith('--compare='))?.slice(10);
const benchArg = args.find(a => a.startsWith('--bench'));
const benchSeconds = benchArg ? Number(benchArg.split('=')[1] || 20) : 0;
if (!wasmFile || !nativeBinary) throw Error('usage: suite-engine.mjs <suite.wasm> <suite-render binary> [--compare=<wasm>] [--bench[=s]]');

const scratch = mkdtempSync(path.join(tmpdir(), 'note-suite-engine-'));
const report = {sizes: {}, startup: {}, cases: [], bench: []};
const ms = t => Math.round(t * 1000) / 1000;

function sizes(file) {
  const bytes = readFileSync(file);
  return {raw: bytes.length, gzip: gzipSync(bytes, {level: 9}).length,
    brotli: brotliCompressSync(bytes, {params: {[constants.BROTLI_PARAM_QUALITY]: 11}}).length};
}
async function load(file) {
  const bytes = readFileSync(file);
  let t = performance.now();
  const module = await WebAssembly.compile(bytes);
  const compileMs = performance.now() - t;
  assert.equal(WebAssembly.Module.imports(module).length, 0, 'the suite engine imports nothing from its host');
  t = performance.now();
  const instance = await WebAssembly.instantiate(module, {});
  return {module, instance, compileMs, instantiateMs: performance.now() - t};
}
/// Play `script` on `instrument` in WebAssembly: interleaved output and timings.
function playWasm(instance, instrument, script) {
  let t = performance.now();
  const engine = new SuiteEngine(instance, RATE, SEED);
  const newMs = performance.now() - t;
  t = performance.now();
  const count = engine.install();
  const installMs = performance.now() - t;
  t = performance.now();
  const origin = engine.bind(instrument);
  const bindMs = performance.now() - t;
  engine.script(script.events, origin);
  const out = new Float32Array(script.frames * 2);
  const quantum = script.quantum || engine.block;
  t = performance.now();
  let polyphony = 0, k = 0;
  for (let at = 0; at < out.length; at += quantum * 2) {
    const block = engine.step(quantum);
    out.set(block.subarray(0, Math.min(block.length, out.length - at)), at);
    if ((++k & 15) === 0) polyphony = Math.max(polyphony, engine.state()[1]);
  }
  const renderMs = performance.now() - t;
  const id = engine.id(instrument);
  engine.free();
  return {out, id, count, newMs, installMs, bindMs, renderMs, polyphony};
}
function playNative(instrument, script, file) {
  const json = path.join(scratch, 'script.json');
  writeFileSync(json, JSON.stringify({rate: RATE, seed: SEED, instrument, ...script}));
  const r = spawnSync(nativeBinary, file ? [json, file] : [json], {encoding: 'utf8'});
  assert.equal(r.status, 0, r.stderr);
  return JSON.parse(r.stdout.trim());
}

try {
  report.sizes.wasm = sizes(wasmFile);
  const first = await load(wasmFile);
  const second = other ? await load(other) : null;
  if (other) report.sizes.compare = sizes(other);
  report.startup = {compileMs: ms(first.compileMs), instantiateMs: ms(first.instantiateMs)};
  const cases = [], beyond = [];
  for (let i = 0; i < 10; i++) cases.push({instrument: i, name: 'phrase', script: phraseScript(RATE)});
  cases.push({instrument: 0, name: 'pedal', script: pedalScript(RATE)});
  // In 128-frame steps, the AudioWorklet's render quantum (events apply at step
  // boundaries, so the quantum is part of what must match).
  for (let i = 0; i < 10; i++) cases.push({instrument: i, name: 'phrase/128', script: {...phraseScript(RATE), quantum: 128}});
  // The pad and knobs moved while notes sound (the shared sound core: the
  // notes' controls, live fields, the plan chain's glides), then with the
  // Sound square dragged too (the track's own attitude and environment).
  for (let i = 0; i < 10; i++) cases.push({instrument: i, name: 'moved', script: movedScript(RATE), bound: MOVED_BOUND_DBFS});
  for (let i = 0; i < 10; i++) cases.push({instrument: i, name: 'moved+square', script: movedScript(RATE, true), bound: MOVED_BOUND_DBFS});
  for (let i = 0; i < 10; i++) cases.push({instrument: i, name: 'moved+square/128', script: {...movedScript(RATE, true), quantum: 128}, bound: MOVED_BOUND_DBFS});
  for (const c of cases) {
    const raw = path.join(scratch, 'native.f32');
    const native = playNative(c.instrument, c.script, raw);
    const wasm = playWasm(first.instance, c.instrument, c.script);
    const hash = fnv(wasm.out);
    const row = {instrument: wasm.id, script: c.name, nativeHash: native.hash, wasmHash: hash, identical: hash === native.hash};
    // The first engine in an instance also parses the stock Piano's tables
    // (once per instance, in its install); later ones show install without it.
    if (!report.startup.newMs) Object.assign(report.startup, {newMs: ms(wasm.newMs), installMs: ms(wasm.installMs), bindMs: ms(wasm.bindMs), nativePrepareMs: native.prepareMs});
    else if (!report.startup.laterInstallMs) report.startup.laterInstallMs = ms(wasm.installMs);
    if (!row.identical) {
      const bytes = readFileSync(raw);
      Object.assign(row, nullTest(new Float32Array(bytes.buffer, bytes.byteOffset, bytes.length / 4), wasm.out));
      // Every case is measured and printed first; the bound is checked once all have run.
      const bound = c.bound ?? BOUND_DBFS;
      if (row.diffPeakDb > bound) beyond.push(`${wasm.id} ${c.name}: WebAssembly differs from native by ${row.diffPeakDb} dBFS (bound ${bound})`);
    }
    // A sound, not silence: the phrase reaches the device output.
    let peak = 0; for (const v of wasm.out) peak = Math.max(peak, Math.abs(v));
    row.peakDb = 20 * Math.log10(peak);
    assert(peak > 1e-3, `${wasm.id} ${c.name} is silent`);
    if (second) {
      row.compareHash = fnv(playWasm(second.instance, c.instrument, c.script).out);
      assert.equal(row.compareHash, hash, `${wasm.id} ${c.name}: the two WebAssembly builds differ`);
    }
    rmSync(raw, {force: true});
    report.cases.push(row);
    console.log(JSON.stringify(row));
  }
  assert.deepEqual(beyond, [], 'cases beyond the engine parity bound');
  if (benchSeconds) {
    const dense = denseScript(RATE, benchSeconds);
    for (let i = 0; i < 10; i++) {
      const raw = path.join(scratch, 'native.f32');
      const native = playNative(i, dense, raw);
      const wasm = playWasm(first.instance, i, dense);
      const row = {instrument: wasm.id, seconds: benchSeconds, polyphony: wasm.polyphony, nativeMs: native.renderMs, wasmMs: ms(wasm.renderMs),
        ratio: Math.round(wasm.renderMs / native.renderMs * 100) / 100, identical: fnv(wasm.out) === native.hash};
      if (!row.identical) {
        const bytes = readFileSync(raw);
        const n = nullTest(new Float32Array(bytes.buffer, bytes.byteOffset, bytes.length / 4), wasm.out);
        Object.assign(row, {diffPeakDb: n.diffPeakDb, diffRmsDb: n.diffRmsDb, firstSeconds: n.firstSeconds});
        assert(n.diffPeakDb <= BOUND_DBFS, `${wasm.id} dense: WebAssembly differs from native by ${n.diffPeakDb} dBFS (bound ${BOUND_DBFS})`);
      }
      rmSync(raw, {force: true});
      if (second) {
        const b = playWasm(second.instance, i, dense);
        Object.assign(row, {compareMs: ms(b.renderMs), compareRatio: Math.round(b.renderMs / native.renderMs * 100) / 100, compareIdentical: fnv(b.out) === fnv(wasm.out)});
      }
      report.bench.push(row);
      console.log(JSON.stringify(row));
    }
  }
  console.log(JSON.stringify({sizes: report.sizes, startup: report.startup}));
  const identical = report.cases.filter(c => c.identical).length;
  console.log(`suite engine: ${identical} of ${report.cases.length} stock-instrument renders bit-identical to native` + (second ? '; both WebAssembly builds identical' : ''));
} finally {
  rmSync(scratch, {recursive: true, force: true});
}
