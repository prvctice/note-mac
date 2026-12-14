// Real web host, song control and page bridge. Hold the 25 ms heartbeat so a
// key can only reach the interface early if the host actually wakes the reader.
import assert from 'node:assert/strict';
import {installWebHostRig} from './lib/web-host-rig.mjs';

const rig = installWebHostRig();
globalThis.window = globalThis;
document.addEventListener = () => {};
document.getElementById = () => null;
const heartbeats = new Map(), timeout = globalThis.setTimeout, cancel = globalThis.clearTimeout;
let timerId = 0;
globalThis.setTimeout = (fn, ms, ...args) => {
  if (ms !== 25) return timeout(fn, ms, ...args);
  const id = --timerId;
  heartbeats.set(id, () => { heartbeats.delete(id); fn(...args); });
  return id;
};
globalThis.clearTimeout = id => {
  if (!heartbeats.delete(id)) cancel(id);
};
const settle = () => new Promise(resolve => setImmediate(resolve));
const hook = rig.hook();
globalThis.__NOTE_WEB_HOST__ = hook;
await hook.ready();
const client = await import('../src/desktop/client.js');
const deliveries = [];
client.subscribeEvents(s => deliveries.push(s.events));
await settle();
assert.equal(heartbeats.size, 1, 'one fallback heartbeat');
const count = deliveries.length;
[...heartbeats.values()][0]();
await settle();
assert.equal(deliveries.length, count + 1, 'a quiet page still gets clock and health');
assert.equal(heartbeats.size, 1);

await client.desktopSend({type: 'on', midi: 60, velocity: .7, x: null, y: null});
await settle();
assert.deepEqual(deliveries.at(-1).map(e => e.type), ['voiceOn', 'lightOn']);
assert.equal(heartbeats.size, 1, 'a note cancels the old timer before rearming');
await client.desktopSend({type: 'off', midi: 60});
await settle();
assert.deepEqual(deliveries.at(-1).map(e => e.type), ['voiceOff', 'lightOff']);

// Two pad hits in one worklet message share one delivery. A hit received
// while the page handles that delivery is read on the next turn.
const hits = n => rig.node().port.deliver({type: 'hits',
  hits: Array.from({length: n}, (_, i) => ({pad: 36 + i, voice: i, velocity: .8, step: 0}))});
const before = deliveries.length;
const off = client.subscribeEvents(s => {
  if (s.events.some(e => e.type === 'hit')) { off(); hits(1); }
});
hits(2);
await settle();
assert.deepEqual(deliveries.slice(before).map(batch => batch.map(e => e.type)),
  [['hit', 'lightOn', 'hit', 'lightOn'], ['hit', 'lightOn']]);
const sequences = deliveries.flat().map(e => e.sequence);
assert.deepEqual(sequences, Array.from({length: 10}, (_, i) => i + 1), 'each edge once, in order');
assert.equal(heartbeats.size, 1);

// A failed read must yield to the retry timer even when the queue is nonempty.
const invoke = hook.core.invoke;
let reads = 0;
hook.core.invoke = (command, args) => {
  if (command === 'desktop_events' && ++reads === 1) return Promise.reject(Error('test read failed'));
  return invoke(command, args);
};
hits(1);
await settle();
assert.equal(reads, 1, 'no immediate retry with unread events');
[...heartbeats.values()][0]();
await settle();
assert.equal(reads, 2);
assert.deepEqual(deliveries.at(-1).map(e => e.type), ['hit', 'lightOn']);
console.log('PASS web key, release and drum feedback before the heartbeat, ordered bursts, idle clock and timed retry');
process.exit(0);
