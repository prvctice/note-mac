// The desktop bridge in Node, without a browser: a fake `__TAURI__.core.invoke` behind the real src/desktop/client.ts,
// for modules that follow the state lane (make.ts, songs.ts, export.ts …). Nothing opens a window, nothing sounds.
// The three polling lanes are held: `poll()` runs one turn of each. `publish(changes)` queues StateChange entries
// (protocol.generated.ts) for the next state poll as one delta, as the native host publishes them.
//
//   const desk = await nodeDesktop({answer: {desktop_songs: args => …, desktop_panel: args => …}});
//   const make = await import('../src/desktop/make.js');   // import modules AFTER nodeDesktop()
//   await desk.publish([{type: 'instrumentCapture', value: {...}}]);   // published and polled
//   desk.calls('desktop_panel')                                       // the invokes the page made, by name
//
// Each test file is one process: the client is one module instance, as in a page.
import {DESKTOP_BRIDGE_VERSION as version} from '../../src/platform/protocol.generated.js';

export async function nodeDesktop({answer = {}, search = ''} = {}) {
  const lanes = new Map([[25, []], [50, []], [100, []]]), nativeTimeout = globalThis.setTimeout;
  const invoked = [];
  let revision = 1, queued = [];
  const health = {phase: 'ready', ready: true, done: false, error: null, monitor: true, hardMuted: false};
  const items = new Map();
  globalThis.location = {search};
  globalThis.localStorage = {getItem: k => items.has(k) ? items.get(k) : null, setItem: (k, v) => { items.set(k, String(v)); }, removeItem: k => { items.delete(k); }, key: i => [...items.keys()][i] ?? null, get length() { return items.size; }};
  globalThis.window = globalThis;
  globalThis.addEventListener ||= () => {};
  globalThis.removeEventListener ||= () => {};
  globalThis.document = {body: {inert: false}, hidden: false, getElementById() { return null; }, querySelector() { return null; }, addEventListener() {}, removeEventListener() {}};
  globalThis.setTimeout = (fn, delay, ...args) => lanes.has(delay) ? (lanes.get(delay).push(fn), 0) : nativeTimeout(fn, delay, ...args);
  const full = () => ({version, revision, baseRevision: revision, full: true, changes: [{type: 'health', value: health},
    {type: 'loop', value: {revision: 0, notes: [], regions: [], takes: [[], []], quantize: [0, 0], document: null}},
    {type: 'transport', value: {state: {state: 'empty'}, position: 0, tempo: 100}}]});
  globalThis.__TAURI__ = {core: {async invoke(name, args) {
    invoked.push([name, args]);
    if (name === 'desktop_events') return {version, closeRequest: null, health, clock: null, events: [], receipts: {received: 0, voiceOn: 0, voiceOff: 0, lightOn: 0, lightOff: 0, moves: 0, resets: 0, dropped: 0, lastSequence: 0, lastAudioFrame: null, lastControlSeconds: null, producerClosed: false, fault: null}};
    if (name === 'desktop_state') {
      if (args.afterRevision === 0) return full();
      const base = args.afterRevision, changes = queued; queued = [];
      if (changes.length) revision++;
      return {version, revision, baseRevision: base, full: false, changes};
    }
    if (name === 'desktop_meters') return {version, audioTime: 0, peak: 0, rms: 0, strips: null};
    if (answer[name]) return answer[name](args);
    return null;
  }}};
  const settle = async () => { for (let n = 0; n < 20; n++) await Promise.resolve(); };
  /** One turn of each lane (events, state, meters). */
  const poll = async () => { for (const delay of [25, 100, 50]) { const fns = lanes.get(delay).splice(0); for (const fn of fns) fn(); } await settle(); };
  const client = await import('../../src/desktop/client.js');
  await settle(); await poll();
  return {
    client, poll, settle,
    /** Publish StateChange entries in the next delta and poll it. */
    async publish(changes) { queued.push(...changes); await poll(); },
    /** The invokes made (by name), with their arguments. */
    calls: name => invoked.filter(([n]) => n === name).map(([, args]) => args),
    /** The desktop_command messages sent, by type. */
    commands: type => invoked.filter(([n, a]) => n === 'desktop_command' && (!type || a?.message?.type === type)).map(([, a]) => a.message),
    storage: items,
  };
}
