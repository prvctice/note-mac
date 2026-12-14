// Read-only reconciliation of actual window, audio-clock, document and device evidence.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
await import('./verify.mjs');
const report = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const restored = report.qa.mode === 'TargetRestore';
assert(restored || report.qa.mode === 'TargetSwitch');
assert(report.device.hardMuted && !report.device.monitorEnabled);
assert.equal(report.completion.reason, 'window-close');
assert.equal(report.looper.disposed, true);
assert.equal(report.window.ui.layout.tracksOpen, true);
assert.equal(report.persistence.enabled, true);
assert.deepEqual(report.looper.notes.map(n => [n.track, n.midi, n.velocity]).sort(), [[0, 48, .7], [1, 50, .7]]);
const ui = report.window.ui, states = ui.loopStates;
assert(report.events.some(e => e.kind === 'loop-note-on'), 'The recorded parts are actually played.');
assert.equal(ui.paper.error, null); assert.equal(ui.paper.disposed, true);
assert.equal(ui.paper.received, report.window.visualLane.received); assert.equal(ui.paper.consumed, ui.paper.received);
if (restored) {
  assert.equal(ui.noteOns, 0); assert.equal(ui.noteOffs, 0);
  assert.equal(report.persistence.restored, true); assert.equal(report.persistence.written, 0);
} else {
  assert.equal(ui.noteOns, 2); assert.equal(ui.noteOffs, 2);
  assert(states.some(s => s.mode === 'overdubbing' && s.notes === 1 && s.armed === 1), 'The first part commits to the old target before the second strike.');
  assert(states.some((s, i) => s.notes === 2 && states[i + 1]?.notes === 1 && states[i + 2]?.notes === 2), 'Undo/redo preserve the first part.');
  const inputs = report.window.inputEvents;
  const first = inputs.find(e => e.command === 'On(48)'), second = inputs.find(e => e.command === 'On(50)');
  const arm = inputs.find(e => e.command === 'Loop(Arm(1.0))');
  const off = inputs.find(e => e.command === 'Off(48)');
  assert(first && second && arm && off && first.audioTime < arm.audioTime && arm.audioTime < off.audioTime);
  const rate = report.looper.tempo / 60, a = report.looper.notes.find(n => n.track === 0), b = report.looper.notes.find(n => n.track === 1);
  assert.equal(a.beat, 0);
  assert(Math.abs(a.duration - (arm.audioTime - first.audioTime) * rate) < .02, 'Held note is committed at the track switch.');
  assert(Math.abs(b.beat - (second.audioTime - first.audioTime) * rate) < .02, 'The second part remains on the continuous audio-clock timeline.');
  assert(report.persistence.written > 0);
}
console.log(`PASS native ${report.qa.mode}: first-part ownership, continuous audio-clock placement, playback, history and saved loop.`);
