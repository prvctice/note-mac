// Reconcile real widget actions with captured model, audio and file evidence.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
await import('./verify.mjs');
const report = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const restored = report.qa.mode === 'QuantizeRestore';
assert(restored || report.qa.mode === 'Quantize');
assert(report.device.hardMuted && !report.device.monitorEnabled);
assert.equal(report.completion.reason, 'window-close');
assert.equal(report.looper.disposed, true);
assert.equal(report.persistence.enabled, true);
assert.equal(report.persistence.savedLatest, true);
assert.equal(report.persistence.threadJoined, true);
const ui = report.window.ui;
assert.equal(ui.layout.tracksOpen, true);
assert.equal(ui.paper.error, null);
assert.equal(ui.paper.consumed, ui.paper.received);
assert.equal(ui.paper.received, report.window.visualLane.received);
assert(report.events.some(e => e.kind === 'loop-note-on'), 'The edited part is actually played.');
const states = ui.loopStates.filter(s => s.timing.length === 2);
const changes = states.filter((s, i) => !i || s.quantize[1] !== states[i - 1].quantize[1]);
assert.deepEqual(changes.map(s => s.quantize), (restored ? [.25, 0, .25] : [0, 1, .5, 0, .5, 0, .25]).map(d => [0, d]));
const original = changes.find(s => s.quantize[1] === 0).timing;
const a = original.find(n => n.track === 0), b = original.find(n => n.track === 1);
assert.equal(a.midi, 48); assert.equal(b.midi, 50);
for (const state of changes) {
  assert.deepEqual(state.timing.find(n => n.track === 0), a, 'The other track stays identical.');
  const n = state.timing.find(n => n.track === 1), grid = state.quantize[1];
  assert.equal(n.duration, b.duration, 'Quantize keeps the complete note duration.');
  assert.equal(n.midi, b.midi); assert.equal(n.velocity, b.velocity);
  assert.equal(n.beat, grid ? Math.round(b.beat / grid) * grid : b.beat, 'Each grid uses original timing, including Off.');
}
assert.deepEqual(report.looper.quantize, [0, .25]);
assert.deepEqual(report.looper.notes, changes.at(-1).timing);
const actions = ui.injectedInput.map(e => e.action);
for (const action of ['quantize-second-up', 'grid-off-up', 'undo-up', 'loop-play-up']) assert(actions.includes(action), action);
assert.equal(ui.noteOns, restored ? 0 : 2); assert.equal(ui.noteOffs, restored ? 0 : 2);
if (restored) assert.equal(report.persistence.restored, true);
else {
  for (const action of ['grid-quarter-up', 'grid-eighth-up', 'redo-up', 'grid-sixteenth-up']) assert(actions.includes(action), action);
  const inputs = report.window.inputEvents;
  const first = inputs.find(e => e.command === 'On(48)'), second = inputs.find(e => e.command === 'On(50)');
  const arm = inputs.find(e => e.command === 'Loop(Arm(1.0))');
  const rate = report.looper.tempo / 60;
  assert(Math.abs(a.duration - (arm.audioTime - first.audioTime) * rate) < .02);
  assert(Math.abs(b.beat - (second.audioTime - first.audioTime) * rate) < .02);
}
console.log(`PASS native ${report.qa.mode}: simulated egui widget path, independent grids, original timing, durations, other track, undo/redo, playback and save.`);
