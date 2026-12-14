// The website's first-visit line (src/ui/web-about.ts soundStartHint; docs/state-machines/web-scenes.md B1, left there):
// it goes, and stores that it went, only when the web host says sound runs (health's audioUnlock 'running'), not at the
// first gesture: a key the browser refused, or pressed while the engine loaded, leaves it up. On a fake DOM, with the
// host's snapshot as the test gives it. No browser, nothing plays.
//   node tests/web-sound-hint.mjs
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const {document} = require('./lib/fake-dom.cjs')();
globalThis.document = document;
// The app's storage layer has no backend in Node: its two calls here are the test's (a flag kept in a map).
const {NoteStorage} = await import('../src/core/storage.js');
const store = new Map();
NoteStorage.readText = id => store.has(id) ? store.get(id) : null;
NoteStorage.write = (id, value) => { store.set(id, value); return true; };
// The kit's dot screens paint on a canvas: a 2D context that takes every call.
const proto = Object.getPrototypeOf(document.createElement('canvas'));
if (!proto.getContext) proto.getContext = () => new Proxy({}, {get: (_, k) => k === 'canvas' ? null : () => ({})});
// The kit appends text as strings; the stand-in DOM takes elements only.
const append = proto.append;
proto.append = function (...kids) { return append.apply(this, kids.map(k => typeof k === 'string' ? Object.assign(document.createElement('span'), {textContent: k}) : k)); };
const {soundStartHint} = await import('../src/ui/web-about.js');
const hint = () => document.body.children.find(c => c.id === 'web-sound-hint');
const host = () => { const fns = new Set(); let snap = {audioUnlock: 'locked'}; return {read: () => snap, subscribe(fn) { fns.add(fn); return () => fns.delete(fn); }, set(next) { snap = next; for (const fn of [...fns]) fn(snap); }, get listeners() { return fns.size; }}; };
{
  const h = host();
  const el = soundStartHint({document, read: h.read, subscribe: h.subscribe});
  assert.ok(el && hint(), 'shown on a first visit');
  h.set({audioUnlock: 'unlocking'}); assert.ok(hint(), 'a gesture asked for sound: still up');
  h.set({audioUnlock: 'locked'}); assert.ok(hint(), 'the browser refused it: still up');
  assert.equal(store.has('soundHint'), false, 'nothing stored yet');
  h.set({audioUnlock: 'running'}); assert.equal(hint(), undefined, 'sound runs: it goes');
  assert.equal(store.get('soundHint'), '1', 'and the flag is stored');
  assert.equal(h.listeners, 0, 'it stops listening');
}
{
  const h = host();
  assert.equal(soundStartHint({document, read: h.read, subscribe: h.subscribe}), null, 'the flag is kept: not shown again');
  store.delete('soundHint'); h.set({audioUnlock: 'running'});
  assert.equal(soundStartHint({document, read: h.read, subscribe: h.subscribe}), null, 'sound already runs: not shown');
}
console.log('PASS the sound line goes, and is stored, only once the host says sound runs');
