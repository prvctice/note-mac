// The playing surface's coordinates are its own (the split view, src/ui/side-panel.ts, moves the scene's opening right of
// the side panel): a touch's x and y are fractions of the surface the pointer lands on (the event's offsetX/offsetY over
// the host's viewport, the surface's own size), not of the window; the fingertip tag still follows the pointer in page
// coordinates, and a drag's bend is the same wherever the surface sits.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRustCanvasInputBackend} from '../src/input/rust-canvas-touch.js';

const module = new WebAssembly.Module(readFileSync(new URL('../assets/wasm/note_core.wasm', import.meta.url)));
const core = new WebAssembly.Instance(module).exports, backend = createRustCanvasInputBackend(core);

function rig(left, top) {
  const listeners = new Map(), captures = new Set(), on = [], tags = [], drags = [], claims = [];
  const canvas = {style: {cursor: ''},
    addEventListener(type, fn) { listeners.set(type, fn); }, removeEventListener(type) { listeners.delete(type); },
    setPointerCapture(id) { captures.add(id); }, hasPointerCapture(id) { return captures.has(id); }, releasePointerCapture(id) { captures.delete(id); }};
  const voice = {};
  const bus = {on(raw) { on.push(raw); return {midi: 60}; }, voiceAt() { return voice; }, drag(e) { drags.push(e); }, off() {}};
  // The surface: 760 × 700 CSS px whose top-left corner is at (left, top) in the page.
  const host = {ensureAudio() {}, viewport: () => ({width: 760, height: 700}), claim: (x, y) => { claims.push([x, y]); return null; },
    duck: () => null, tag(x, y) { tags.push([x, y]); }, released() {}};
  const api = backend.attach(canvas, bus, host);
  const fire = (type, clientX, clientY) => listeners.get(type)({type, pointerId: 1, clientX, clientY, offsetX: clientX - left, offsetY: clientY - top, preventDefault() {}});
  return {api, fire, on, tags, drags, claims};
}

for (const [left, top] of [[0, 0], [666, 14]]) {
  const r = rig(left, top);
  // A touch a quarter across and a fifth down the surface.
  r.fire('pointerdown', left + 190, top + 140);
  assert.equal(r.on.length, 1, 'a touch plays');
  assert.equal(r.on[0].x, 190 / 760, 'x is a fraction of the surface (left ' + left + ')');
  assert.equal(r.on[0].y, 1 - 140 / 700, 'y is a fraction of the surface, bottom up (top ' + top + ')');
  assert.deepEqual(r.claims[0], [190 / 760, 1 - 140 / 700], 'the scene is asked in the same coordinates');
  assert.deepEqual(r.tags[0], [left + 190, top + 140], 'the fingertip tag follows the pointer in page coordinates');
  r.fire('pointermove', left + 266, top + 140);
  assert.equal(r.drags.length, 1, 'the drag reaches the bus');
  assert.equal(r.drags[0].x, 266 / 760, 'a drag moves in surface coordinates');
  assert.ok(Math.abs(r.drags[0].bend - 76 / 160 * 2) < 1e-12, 'the bend is the same wherever the surface sits (' + r.drags[0].bend + ')');
  assert.deepEqual(r.tags.at(-1), [left + 266, top + 140], 'the tag follows the drag in page coordinates');
  r.fire('pointerup', left + 266, top + 140);
  r.api.dispose();
}
console.log('PASS the playing surface maps a touch to its own fractions; the tag stays in page coordinates');
