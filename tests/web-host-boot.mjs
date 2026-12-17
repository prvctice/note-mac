// The web host's boot (src/web/host-hook.js, docs/state-machines/web-scenes.md B2): one phase, loading → ready |
// failed{error}, owned by the hook and published to the page. A boot that fails (the engine's download, its compile,
// the song control's core, the worklet module, the processor's own start) is answered on every lane as a failed health
// (phase 'failed', ready false, the reason), so the page's own recovery screen shows with its Reload, and Reload
// (desktop_restart) reloads the page: the retry. Before, the rejected boot was cached and every poll rejected again:
// the page stayed at "starting" forever with an error line flickering.
// Pure Node on stand-ins (tests/lib/web-host-rig.mjs): no browser, nothing plays.
//   node tests/web-host-boot.mjs
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {installWebHostRig} from './lib/web-host-rig.mjs';

const BRIDGE = Number(/DESKTOP_BRIDGE_VERSION = (\d+)/.exec(readFileSync(new URL('../src/platform/protocol.generated.ts', import.meta.url), 'utf8'))[1]);
const silence = console.error; console.error = () => {};
// The hook answers a failed boot itself, in the bridge's version: the same number as the host's.
for (const file of ['src/web/host-hook.js', 'src/web/host.js'])
  assert.equal(Number(/(?:BRIDGE_VERSION|VERSION) = (\d+);/.exec(readFileSync(new URL('../' + file, import.meta.url), 'utf8'))[1]), BRIDGE, file + ' speaks the bridge version');

for (const [label, fail, reason] of [
  ['the engine download fails', {engine: 404}, /engine could not load \(404\)/],
  ['the network is gone', {engine: 'network'}, /Failed to fetch/],
  ['the song control\'s core fails', {core: 500}, /song control could not load \(500\)/],
  ['the worklet module fails', {addModule: 'AudioWorklet is not supported'}, /AudioWorklet is not supported/],
  ['the processor cannot start', {processor: 'The engine could not start: no SIMD.'}, /no SIMD/],
]) {
  const rig = installWebHostRig({fail});
  const hook = rig.hook();
  assert.equal(hook.boot.phase, 'loading', label + ': loading before the first call');
  const events = await hook.core.invoke('desktop_events');
  assert.equal(hook.boot.phase, 'failed', label + ': the boot is failed');
  assert.match(hook.boot.error, reason, label + ': the reason is kept');
  assert.equal(events.version, BRIDGE, label + ': answered in the bridge version');
  assert.equal(events.health.phase, 'failed'); assert.equal(events.health.ready, false);
  assert.match(events.health.error, reason, label + ': the events lane carries the reason (the page\'s recovery screen shows it)');
  assert.equal(events.events.length, 0);
  // The next polls answer the same, without starting another boot.
  const contexts = rig.contexts.length;
  const state = await hook.core.invoke('desktop_state', {afterRevision: 0});
  assert.equal(state.version, BRIDGE); assert.equal(state.full, true);
  assert.equal(state.changes.find(c => c.type === 'health').value.phase, 'failed', label + ': the state lane carries it too');
  const meters = await hook.core.invoke('desktop_meters');
  assert.equal(meters.version, BRIDGE);
  assert.equal(rig.contexts.length, contexts, label + ': a failed boot is not retried behind the page\'s back');
  if (rig.contexts.length) assert.equal(rig.context().state, 'closed', label + ': the failed boot\'s AudioContext is closed');
  // A command is refused with the reason; Reload (desktop_restart) reloads the page.
  await assert.rejects(hook.core.invoke('desktop_command', {version: BRIDGE, message: {type: 'on', midi: 60, velocity: .8}}), reason);
  await hook.core.invoke('desktop_restart'); await rig.settle();
  assert.equal(rig.reloads, 1, label + ': Reload reloads the page');
}
console.log('PASS a failed web boot is published as a failed health on every lane, with its reason, and Reload reloads');

{
  const rig = installWebHostRig();
  const hook = rig.hook();
  const events = await hook.core.invoke('desktop_events');
  assert.equal(hook.boot.phase, 'ready'); assert.equal(hook.boot.error, null);
  assert.equal(events.health.phase, 'ready');
  assert.equal(await hook.ready(), await hook.ready(), 'one host');
  assert.equal(rig.contexts.length, 1, 'one boot');
}
console.log('PASS a web boot that works is ready once');

// A Play page can receive a gesture while its instrument catalog is still downloading.
{
  const rig = installWebHostRig();
  const rigFetch = globalThis.fetch;
  const requests = [];
  let finishCatalog;
  const catalog = new Promise(resolve => { finishCatalog = resolve; });
  globalThis.fetch = async url => {
    const file = new URL(url).pathname.split('/').pop();
    requests.push(file);
    if (file === 'host-data.json') return catalog;
    return rigFetch(url);
  };
  const input = {};
  let midiRequests = 0;
  const originalMidi = Object.getOwnPropertyDescriptor(navigator, 'requestMIDIAccess');
  Object.defineProperty(navigator, 'requestMIDIAccess', {configurable: true, value: async () => {
    midiRequests++;
    return {inputs: new Map([['keyboard', input]])};
  }});
  try {
    const hook = rig.hook({bundled: true});
    for (let i = 0; i < 100 && requests.length < 3; i++) await rig.settle();
    assert.deepEqual(requests.sort(), ['host-data.json', 'note_core.wasm', 'note_engine.wasm'], 'all start before the page asks for the host');
    assert.equal(hook.boot.phase, 'loading');
    rig.gesture();
    rig.allow();
    await rig.settle();
    assert.equal(midiRequests, 1, 'MIDI permission requested during the gesture');
    assert.equal(input.onmidimessage, undefined, 'the engine must be ready before routing MIDI');
    finishCatalog({ok: true, json: async () => ({suite: [{id: 'note-piano', document: {name: 'Piano'}}], characters: [], poles: {}})});
    await Promise.all([hook.ready(), hook.core.invoke('desktop_events')]);
    assert.equal(rig.contexts.length, 1, 'the page reuses the eager boot');
    assert.equal(rig.context().state, 'running');
    rig.gesture();
    assert.equal(midiRequests, 1, 'no second permission request after boot');
    input.onmidimessage({data: [0x90, 60, 98]});
    input.onmidimessage({data: [0x80, 60, 0]});
    assert.deepEqual(rig.posted.filter(m => m.key === 60).map(m => m.type), ['on', 'off']);
    assert.equal(rig.posted.find(m => m.type === 'on' && m.key === 60).velocity, 75 / 127);
    input.onmidimessage({data: [0x99, 42, 98]});
    input.onmidimessage({data: [0x99, 42, 0]});
    assert.equal(rig.posted.find(m => m.type === 'on' && m.key === 42).velocity, 98 / 127);
  } finally {
    globalThis.fetch = rigFetch;
    if (originalMidi) Object.defineProperty(navigator, 'requestMIDIAccess', originalMidi);
    else delete navigator.requestMIDIAccess;
  }
}
{
  const rig = installWebHostRig({fail: {data: 404}});
  const hook = rig.hook({bundled: true});
  for (let i = 0; i < 100 && hook.boot.phase === 'loading'; i++) await rig.settle();
  assert.equal(hook.boot.phase, 'failed', 'an early failure is published even before the first UI call');
  const {health} = await hook.core.invoke('desktop_events');
  assert.match(health.error, /instruments could not load \(404\)/);
  assert.equal(rig.context().state, 'closed');
}
console.error = silence;
console.log('PASS the Play build starts independent downloads early, preserves MIDI unlock and reports an early failure');
