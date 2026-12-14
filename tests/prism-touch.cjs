// Prism on the canvas (src/input/canvas-touch.ts, with the app's own scene table (src/core/scenes.ts) and Prism's pointer adapter around a
// stand-in Prism): fingers play the whole scene, even over the object, several at once; a mouse on the object spins it.
const assert = require('node:assert/strict');
const notePath = require('./lib/note-path.cjs'), {attachCanvas} = require('../src/input/canvas-touch.js');
const {bus} = notePath(), held = bus.held, handlers = {};
let spins = 0, moves = 0, ends = 0;
function prismHost() {
  const host = require('./lib/scene-table.cjs')({settings: {ground: 'prism'}, held, globals: {prism: {create: () => ({setActive() {}, frame() {}, beginSpin() { spins++; return true; }, moveSpin() { moves++; }, endSpin() { ends++; }})}}});
  host.mount(); host.sync(); return host;
}
const sceneHost = prismHost();
const canvas = {style: {}, addEventListener(n, f) { handlers[n] = f; }, setPointerCapture() {}, hasPointerCapture() { return true; }, releasePointerCapture() {}};
attachCanvas(canvas, bus, {ensureAudio() {}, viewport: () => ({width: 390, height: 844}), claim: (x, y, e) => sceneHost.pointer(x, y, e), duck: () => null, tag() {}, released() {}});
const event = (id, type, x = 195) => ({pointerId: id, pointerType: type, clientX: x, clientY: 422, preventDefault() {}});
handlers.pointerdown(event(1, 'touch'));
assert.equal(spins, 0, 'touch on an object must not be intercepted for spinning');
assert.equal(held.size, 1, 'touch on an object plays');
handlers.pointerdown(event(2, 'touch', 70)); assert.equal(held.size, 2, 'second finger plays independently');
handlers.pointermove(event(1, 'touch', 210)); assert.equal(held.size, 2);
handlers.pointerup(event(1, 'touch')); assert.equal(held.size, 1);
handlers.pointercancel(event(2, 'touch')); assert.equal(held.size, 0);
handlers.pointerdown(event(3, 'mouse')); assert.equal(spins, 1); assert.equal(held.size, 0);
handlers.pointermove(event(3, 'mouse')); assert.equal(moves, 1);
handlers.pointerup(event(3, 'mouse')); assert.equal(ends, 1);
handlers.pointerdown(event(4, 'touch')); handlers.lostpointercapture(event(4, 'touch')); assert.equal(held.size, 0);
console.log('PASS Prism touch notes, multitouch, move/release/cancel/capture cleanup, and mouse spin');
