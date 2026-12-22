// Start-up compiles (src/core/wasm-module.ts, docs/web/WEB-SPEED.md, "Latency and recovery details"): a WebAssembly file is compiled while it
// downloads (WebAssembly.compileStreaming, which also lets the browser reuse its compiled code on the next visit) when
// the server says application/wasm, else from its bytes as before; and once per page: the app's interface core
// (src/rust-app.ts) and the web host's song control (src/web/host.js) share one compile of note_core.wasm, and the
// engine's compiled module is handed to the worklet (never compiled there). Before: both were fetched and compiled from
// bytes, and the core twice.
// Pure Node on stand-ins (tests/lib/web-host-rig.mjs): no browser, nothing plays.
//   node tests/web-wasm-compile.mjs   (after scripts/build-ts.mjs)
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {installWebHostRig, hostModule} from './lib/web-host-rig.mjs';

const ROOT = new URL('../', import.meta.url);
const CORE = new URL('assets/wasm/note_core.wasm', ROOT);
const bytes = readFileSync(fileURLToPath(CORE));
const streamed = [], fromBytes = [];
const realStreaming = WebAssembly.compileStreaming, realCompile = WebAssembly.compile;
WebAssembly.compileStreaming = async r => { streamed.push(r.url); return realCompile(new Uint8Array(await r.arrayBuffer())); };
WebAssembly.compile = b => { fromBytes.push(b.byteLength); return realCompile(b); };

const {compileWasm} = await import('../src/core/wasm-module.js');
// ===== The helper.
{
  const fetched = [];
  globalThis.fetch = async url => {
    fetched.push(String(url));
    const type = String(url).includes('plain') ? 'application/octet-stream' : 'application/wasm';
    const r = new Response(bytes, {headers: {'content-type': type}});
    Object.defineProperty(r, 'url', {value: String(url)});
    return r;
  };
  const a = new URL('streamed.wasm', ROOT);
  const [m1, m2] = await Promise.all([compileWasm(a, s => 'no ' + s), compileWasm(a, s => 'no ' + s)]);
  assert.ok(m1 instanceof WebAssembly.Module);
  assert.equal(m1, m2, 'one compile per address');
  assert.deepEqual(fetched, [a.href], 'fetched once');
  assert.deepEqual(streamed, [a.href], 'compiled while it downloads (application/wasm)');
  const plain = await compileWasm(new URL('plain.wasm', ROOT), s => 'no ' + s);
  assert.ok(plain instanceof WebAssembly.Module, 'another type: compiled from its bytes, as before');
  assert.equal(streamed.length, 1);
  // A browser without compileStreaming.
  WebAssembly.compileStreaming = undefined;
  assert.ok(await compileWasm(new URL('old.wasm', ROOT), s => 'no ' + s) instanceof WebAssembly.Module, 'no compileStreaming: from bytes');
  // A streaming compile the browser refuses with a TypeError (its own reasons): fetched again and compiled from bytes.
  WebAssembly.compileStreaming = async () => { throw new TypeError('Incorrect response MIME type'); };
  const before = fetched.length;
  assert.ok(await compileWasm(new URL('refused.wasm', ROOT), s => 'no ' + s) instanceof WebAssembly.Module);
  assert.equal(fetched.length - before, 2, 'refused streaming: fetched again, compiled from bytes');
  // A failed download is the caller's error, and is not kept (the next call tries again).
  globalThis.fetch = async () => ({ok: false, status: 404});
  await assert.rejects(compileWasm(new URL('missing.wasm', ROOT), s => 'missing (' + s + ')'), /missing \(404\)/);
  console.log('PASS a WebAssembly file is compiled while it downloads, once per address, from its bytes where it cannot be');
}
// ===== The web host: the engine streamed, the core shared with the app's compile.
{
  WebAssembly.compileStreaming = async r => { streamed.push(r.url); return realCompile(new Uint8Array(await r.arrayBuffer())); };
  streamed.length = 0;
  const rig = installWebHostRig();
  // (A new page: the rig forgot every compile.)
  const plainFetch = globalThis.fetch, fetched = [];
  globalThis.fetch = async url => {
    fetched.push(String(url));
    const r = await plainFetch(url);
    if (!r.ok || !String(url).split('?')[0].endsWith('.wasm')) return r;
    const out = new Response(await r.arrayBuffer(), {headers: {'content-type': 'application/wasm'}});
    Object.defineProperty(out, 'url', {value: String(url)});
    return out;
  };
  // The app compiled its core first (src/rust-app.ts), at the address the host asks for.
  const appCore = await compileWasm(CORE, s => 'core ' + s);
  const {createWebHost} = await hostModule();
  await createWebHost({query: new URLSearchParams('engine=web&mute=1')});
  const cores = fetched.filter(u => u.includes('note_core.wasm')), engines = fetched.filter(u => u.includes('note_engine.wasm'));
  assert.equal(cores.length, 1, 'the host compiled no second copy of the core: ' + cores.length + ' fetches');
  assert.equal(engines.length, 1);
  assert.ok(streamed.some(u => u.includes('note_engine.wasm')), 'the engine is compiled while it downloads');
  assert.ok(rig.node().options.processorOptions.module instanceof WebAssembly.Module, 'and handed to the worklet compiled');
  assert.ok(appCore instanceof WebAssembly.Module);
  console.log('PASS the web host streams the engine\'s compile and shares the app\'s compile of the core');
}
WebAssembly.compileStreaming = realStreaming; WebAssembly.compile = realCompile;
process.exit(0);
