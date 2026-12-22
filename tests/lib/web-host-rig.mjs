// The web host (src/web/host.js) and its hook (src/web/host-hook.js) in Node, on stand-ins for the browser: a fake
// AudioContext whose resume() the test settles and whose state it changes (statechange), a fake AudioWorkletNode whose
// processor the test speaks for (ready, error, processorerror), window gesture listeners the test fires, and a fetch
// that serves the repository's files (the engine's file is the interface core's bytes: it is only compiled, never run;
// the processor is the test's). The interface core (assets/wasm/note_core.wasm) runs for real: the song control.
// Nothing plays, no browser.
//   const rig = installWebHostRig({fail: {engine: 404}});  // then: const hook = await rig.hook(); hook.core.invoke(...)
import {readFileSync, existsSync} from 'node:fs';
import {fileURLToPath, pathToFileURL} from 'node:url';
import vm from 'node:vm';
import {forgetCompiledWasm} from '../../src/core/wasm-module.js';

const ROOT = new URL('../../', import.meta.url);
const SUITE = [...readFileSync(new URL('rust/instrument/src/suite.rs', ROOT), 'utf8').matchAll(/\(\s*"(note-[a-z0-9-]+)",\s*include_str!/g)].map(m => m[1]);

export function installWebHostRig({fail = {}, autoReady = true} = {}) {
  // A new page: no WebAssembly compiled yet (src/core/wasm-module.ts keeps one compile per address per page).
  forgetCompiledWasm();
  const rig = {contexts: [], nodes: [], posted: [], listeners: new Map(), reloads: 0, logs: [], fail};
  // ===== window: gesture listeners, the page's document and location.
  globalThis.addEventListener = (type, fn) => { if (!rig.listeners.has(type)) rig.listeners.set(type, new Set()); rig.listeners.get(type).add(fn); };
  globalThis.removeEventListener = (type, fn) => { rig.listeners.get(type)?.delete(fn); };
  rig.gesture = (type = 'pointerdown') => { for (const fn of [...(rig.listeners.get(type) || [])]) fn({type}); };
  globalThis.document = {baseURI: ROOT.href, querySelector: () => null, currentScript: null};
  globalThis.location = {search: '?engine=web&mute=1', href: ROOT.href + 'index.html?engine=web&mute=1', reload() { rig.reloads++; }};
  // ===== fetch: the repository's files; the engine's is the core's bytes; failures on request.
  globalThis.fetch = async url => {
    const href = String(url), path = fileURLToPath(href.split('?')[0]);
    const status = href.includes('note_engine.wasm') ? fail.engine : href.includes('note_core.wasm') ? fail.core : href.includes('rust/instrument') || href.includes('host-data.json') ? fail.data : undefined;
    if (status === 'network') throw new TypeError('Failed to fetch');
    if (status) return {ok: false, status};
    const file = href.includes('note_engine.wasm') ? fileURLToPath(new URL('assets/wasm/note_core.wasm', ROOT)) : path;
    if (!existsSync(file)) return {ok: false, status: 404};
    const bytes = readFileSync(file);
    return {ok: true, status: 200, arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
      text: async () => bytes.toString('utf8'), json: async () => JSON.parse(bytes.toString('utf8'))};
  };
  // ===== Web Audio.
  class FakeParam { constructor(v) { this.value = v; } }
  class FakeNode { connect() {} disconnect() {} }
  globalThis.AudioContext = class FakeAudioContext {
    constructor() {
      this.state = 'suspended'; this.currentTime = 0; this.sampleRate = 48000; this.destination = new FakeNode(); this.resumes = [];
      this.onstatechange = null; this.stateListeners = new Set();
      this.audioWorklet = {addModule: () => fail.addModule ? Promise.reject(new Error(fail.addModule)) : Promise.resolve()};
      rig.contexts.push(this);
    }
    /** A resume the test settles: rig.allow() or rig.refuse(). */
    resume() { return new Promise((resolve, reject) => { this.resumes.push({resolve, reject}); }); }
    close() { this.state = 'closed'; return Promise.resolve(); }
    addEventListener(type, fn) { if (type === 'statechange') this.stateListeners.add(fn); }
    removeEventListener(type, fn) { if (type === 'statechange') this.stateListeners.delete(fn); }
    /** The browser moves the context (a resume allowed, an interruption): statechange fires. */
    become(state) { this.state = state; const e = {type: 'statechange'}; this.onstatechange?.(e); for (const fn of [...this.stateListeners]) fn(e); }
    createGain() { const g = new FakeNode(); g.gain = new FakeParam(1); return g; }
    createAnalyser() { const a = new FakeNode(); a.fftSize = 2048; a.frequencyBinCount = 1024; a.getFloatTimeDomainData = () => {}; a.getFloatFrequencyData = () => {}; return a; }
    getOutputTimestamp() { return {contextTime: this.currentTime, performanceTime: 0}; }
  };
  globalThis.AudioWorkletNode = class FakeWorkletNode extends FakeNode {
    constructor(context, name, options) {
      super(); this.context = context; this.options = options; this.onprocessorerror = null; this.errorListeners = new Set();
      const node = this;
      this.port = {onmessage: null, postMessage(m) { rig.posted.push(m); }, deliver(data) { node.port.onmessage?.({data}); }};
      rig.nodes.push(this);
      if (autoReady) queueMicrotask(() => rig.ready());
    }
    addEventListener(type, fn) { if (type === 'processorerror') this.errorListeners.add(fn); }
    /** The browser stops the processor (a throw in process()). */
    crash() { const e = {type: 'processorerror'}; this.onprocessorerror?.(e); for (const fn of [...this.errorListeners]) fn(e); }
  };
  rig.context = () => rig.contexts.at(-1);
  rig.node = () => rig.nodes.at(-1);
  rig.ready = () => rig.node().port.deliver(fail.processor ? {type: 'error', error: fail.processor} : {type: 'ready', instruments: SUITE.map(id => ({id})), kits: [], latency: 0});
  /** The browser allows (or refuses) the oldest pending resume. */
  rig.allow = () => { const c = rig.context(), r = c.resumes.shift(); c.become('running'); r.resolve(); };
  rig.refuse = () => { const r = rig.context().resumes.shift(); r.reject(new DOMException('The request is not allowed by the user agent.', 'NotAllowedError')); };
  rig.settle = () => new Promise(r => setTimeout(r, 0));
  /** The hook as the page runs it (a classic script), its host.js imported by Node. `page`: the page's own globals. */
  rig.hook = ({bundled = false, page = {}} = {}) => {
    const window = {URL, URLSearchParams, Promise, Error, String, Date, setTimeout, clearTimeout, console, location: globalThis.location,
      document: {querySelector: () => bundled ? {content: 'web'} : null, currentScript: {src: new URL('src/web/host-hook.js', ROOT).href}}, ...page};
    window.window = window;
    const context = vm.createContext(window);
    new vm.Script(readFileSync(new URL('src/web/host-hook.js', ROOT), 'utf8'), {filename: 'host-hook.js',
      importModuleDynamically: vm.constants.USE_MAIN_CONTEXT_DEFAULT_LOADER}).runInContext(context);
    return window.__NOTE_WEB_HOST__;
  };
  rig.SUITE = SUITE;
  return rig;
}
export const hostModule = () => import(pathToFileURL(fileURLToPath(new URL('src/web/host.js', ROOT))).href);
