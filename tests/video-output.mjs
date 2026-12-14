// Exercise both halves across real asynchronous channels with stand-ins for the Mac host and canvas.
import assert from 'node:assert/strict';
import {setTimeout as wait} from 'node:timers/promises';
import {sceneSender, outputSize} from '../src/desktop/video-out.js';

assert.equal(sceneSender(() => null), null);
assert.deepEqual(outputSize(720, 420, true), [720, 420]);
assert.deepEqual(outputSize(2160, 3840, false), [720, 1280]);
assert.deepEqual(outputSize(2048, 2048, true), [1080, 1080]);
const channels = [];
globalThis.BroadcastChannel = class extends BroadcastChannel {
  constructor(name) { super(name); channels.push(this); }
};
const actions = [];
let options = {fill: false, high: false, black: false};
globalThis.__TAURI__ = {core: {invoke: async (cmd, {request}) => {
  assert.equal(cmd, 'desktop_video');
  actions.push(request.action);
  return {active: 'preview', options};
}}};
globalThis.window = new EventTarget();
globalThis.getComputedStyle = () => ({backgroundColor: 'black'});
const input = {width: 3840, height: 2160};
let reads = 0, writes = 0, refresh;
const screen = {style: {}, hidden: true, getContext: () => ({putImageData() { writes++; }})};
const surface = {getContext: () => ({
  drawImage(source) { assert.equal(source, input); reads++; },
  fillRect() {},
  getImageData(x, y, width, height) { return {width, height}; },
})};
globalThis.document = {querySelector: () => screen, createElement: () => surface, body: {}};
const tick = sceneSender(() => input);
const change = patch => {
  options = {...options, ...patch};
  window.dispatchEvent(new CustomEvent('note-video', {detail: options}));
};
const until = async predicate => {
  for (let i = 0; i < 100 && !predicate(); i++) { tick(); await wait(6); }
  assert.ok(predicate());
};
const interval = globalThis.setInterval;
try {
  tick();
  assert.equal(reads, 0);
  globalThis.setInterval = cb => { refresh = cb; return 1; };
  await import('../src/video-screen.js');
  await until(() => writes === 1);
  assert.deepEqual([screen.hidden, screen.width, screen.height, screen.style.objectFit], [false, 1280, 720, 'contain']);
  await wait(45);
  for (let i = 0; i < 30; i++) tick();
  assert.equal(reads, 2);
  change({black: true}); // Drop the frame currently in flight.
  await wait(45);
  tick();
  assert.deepEqual([screen.hidden, writes, reads], [true, 1, 2]);
  change({black: false, high: true, fill: true});
  await until(() => writes === 2);
  assert.deepEqual([screen.hidden, screen.width, screen.height, screen.style.objectFit], [false, 1920, 1080, 'cover']);
  await refresh();
  window.dispatchEvent(Object.assign(new Event('keydown'), {key: 'Escape'}));
  assert.deepEqual(actions, ['status', 'status', 'stop']);
  window.dispatchEvent(new Event('pagehide'));
  await wait(45);
  tick();
  assert.equal(reads, 3);
  console.log('Video Out: preview, sizing, frame pacing, blackout, resume and stop passed.');
} finally {
  globalThis.setInterval = interval;
  for (const ch of channels) ch.close();
}
