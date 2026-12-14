// The normalizer's pitch rules (src/core/note-normalizer.ts) in all 12 keys: Free transposition, In key snapping, the
// canvas range and MIDI bounds.
const assert = require('node:assert/strict');
const notePath = require('./lib/note-path.cjs');
const {normalizer: n, settings} = notePath({settings: {root: 0, scale: 'major', scaleMode: 'chromatic'}});
n.setKeys(48, 72);
for (let root = 0; root < 12; root++) {
  settings.root = root; settings.scaleMode = 'chromatic'; n.rebuild();
  for (let m = 36; m < 85; m++) assert.equal(n.quantize(m), m + root);
  assert.equal(n.canvasNotes.length, 37); assert.equal(n.canvasNotes[0], 48 + root); assert.equal(n.canvasNotes.at(-1), 84 + root);
  assert.equal(n.pitchLow(), 48 + root); assert.equal(n.pitchHigh(), 84 + root, 'the canvas reaches an octave past the top key');
  settings.scaleMode = 'scale'; n.rebuild(); for (let m = 0; m < 128; m++) { const q = n.quantize(m); assert(q >= 0 && q <= 127); assert(n.scalePcs.includes(q % 12)); }
  assert(n.canvasNotes.every(m => n.scalePcs.includes(m % 12)));
}
assert.equal(n.transpose(125), 127);
// In key snaps up first, then down, by the scale's pitch classes from the root.
settings.root = 2; settings.scale = 'major'; settings.scaleMode = 'scale'; n.rebuild();
assert.deepEqual([...n.scalePcs], [2, 4, 6, 7, 9, 11, 1]);
assert.equal(n.quantize(60), 62, 'C fingering in D major sounds D'); assert.equal(n.quantize(61), 64, 'C# fingering -> D# -> E (up first)');
assert.equal(n.quantize(65), 67, 'F fingering -> G');
// The canvas spreads the range left to right; an octave shift moves keys and canvas together.
assert.equal(n.canvasPitch(0), n.pitchLow()); assert.equal(n.canvasPitch(1), n.canvasNotes.at(-1)); assert.equal(n.canvasPitch(-1), n.pitchLow(), 'clamped');
n.setKeys(36, 60); n.rebuild(); assert.equal(n.pitchLow(), 38); assert.equal(n.canvasNotes[0], 38);
// In key, exactly: every scale, root and pitch snaps to the nearest pitch of the scale inside 0..127, the upper one on
// a tie (worked out here by sorting every candidate, not by the normalizer's search).
const {SCALES} = require('../src/core/note-normalizer.js');
for (const scale of Object.keys(SCALES)) for (let root = 0; root < 12; root++) {
  settings.root = root; settings.scale = scale; settings.scaleMode = 'scale'; n.rebuild();
  const pcs = SCALES[scale].map(s => (s + root) % 12), candidates = [...Array(128).keys()].filter(p => pcs.includes(p % 12));
  for (let input = -12; input < 140; input++) {
    const m = Math.min(127, Math.max(0, input + root));
    const want = [...candidates].sort((a, b) => Math.abs(a - m) - Math.abs(b - m) || b - a)[0];
    assert.equal(n.quantize(input), want, scale + ' on ' + root + ': ' + input);
  }
}
// The canvas: the nearest of its notes (rounded, not floored) across the range, by height for velocity (0.35 + 0.6 y,
// kept to 0.2..1).
settings.root = 0; settings.scale = 'major'; settings.scaleMode = 'chromatic'; n.setKeys(48, 72); n.rebuild();
const span = n.canvasNotes.length - 1;
for (let k = 0; k < span; k++) {
  assert.equal(n.canvasPitch((k + .4) / span), n.canvasNotes[k], 'x just past a note keeps it: ' + k);
  assert.equal(n.canvasPitch((k + .6) / span), n.canvasNotes[k + 1], 'x nearer the next note takes it: ' + k);
}
const vel = y => n.normalize({source: 'canvas', x: .5, y}).velocity;
assert.deepEqual([0, .25, .5, 1].map(vel).map(v => +v.toFixed(6)), [.35, .5, .65, .95], 'canvas velocity: 0.35 + 0.6 of the height');
assert.equal(vel(-1), .2); assert.equal(vel(2), 1, 'kept to 0.2..1');
// The facade's notes: velocity as given (0 included), 0.7 when none is given (undefined or null).
const facade = v => n.normalize({source: 'facade', midi: 60, velocity: v}).velocity;
assert.equal(n.normalize({source: 'facade', midi: 60}).velocity, .7); assert.equal(facade(null), .7); assert.equal(facade(0), 0); assert.equal(facade(.3), .3);
console.log('PASS 12 keys: Free transposition, In key snapping (exact, every scale), canvas range, rounding and velocity, MIDI bounds, the facade\'s velocity');
