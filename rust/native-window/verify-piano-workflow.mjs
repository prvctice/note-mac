// Read-only acceptance of real native Piano/Felt window captures.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
await import('./verify.mjs');
const report = JSON.parse(readFileSync(process.argv[2], 'utf8'));
assert(['Piano', 'PianoRestore', 'Felt', 'FeltRestore'].includes(report.qa.mode));
const restored = report.qa.mode.endsWith('Restore');
const lead = report.qa.mode.startsWith('Felt') ? 'lofi' : 'piano';
const ui = report.window.ui;
assert(report.device.hardMuted && !report.device.monitorEnabled);
assert.equal(report.completion.reason, 'window-close');
assert.equal(ui.closeRequests, 1);
assert.equal(ui.noteOns, restored ? 2 : 4);
assert.equal(ui.noteOffs, restored ? 1 : 3);
assert.equal(ui.pointerCaptures, 0);
assert.deepEqual(report.instruments.tracks, [lead, 'vibraphone']);
assert.equal(report.instruments.selected, lead);
assert.equal(report.instruments.selectionDisposed, true);
assert.equal(report.instruments.followQueued, false);
assert.equal(report.looper.disposed, true);
assert.deepEqual(report.looper.notes.map(n => [n.track, n.midi, n.velocity]).sort(), [[0, 48, .7], [1, 50, .7]]);
const starts = report.commands.filter(row => ['start', 'pending-piano'].includes(row.intent.kind));
assert.deepEqual([...new Set(starts.map(row => row.intent.instrument))].sort(), [lead, 'vibraphone'].sort());
const piano = starts.filter(row => row.intent.instrument === lead);
assert(piano.length > 0 && piano.every(row => row.intent.kind === 'pending-piano'));
for (const start of piano) {
  const commands = report.commands.filter(row => row.slot === start.slot && row.generation === start.generation);
  assert.equal(commands.filter(row => row.intent.kind === 'attach-piano').length, 1);
  assert(commands.some(row => row.intent.kind === 'disconnect' && row.status === 'Ok'));
}
const closing = piano.at(-1);
assert(report.commands.some(row => row.slot === closing.slot && row.generation === closing.generation && row.intent.kind === 'envelope' && row.intent.endKind === 'Stop'));
for (const event of report.events.filter(row => row.kind === 'loop-note-on')) {
  const matches = starts.filter(row => row.intent.midi === event.midi && Math.abs(row.intent.requestedTime - event.when) < 1e-10);
  assert.equal(matches.length, 1);
  assert.equal(matches[0].intent.instrument, event.track === 0 ? lead : 'vibraphone');
}
if (restored) assert.deepEqual([...new Set(report.events.filter(row => row.kind === 'loop-note-on').map(row => row.track))].sort(), [0, 1]);
assert.equal(ui.layout.soundOpen, true);
assert.equal(ui.layout.instrumentSelectors.length, 9);
if(ui.layout.soundPanel?.source==='original-instrument-page') {
  assert(ui.layout.instrumentSelectorsVisible.some(Boolean), 'The original list scrolls in a short scene.');
  assert(ui.layout.instrumentSelectors.every(r=>r && r.height>=43.999 && r.width>=44));
} else assert(ui.layout.instrumentSelectorsVisible.every(Boolean));
assert.equal(ui.layout.soundAttack, null);
assert(ui.layout.soundRelease?.height >= 44);
assert.equal(ui.paper.error, null);
assert.equal(ui.paper.disposed, true);
assert.equal(ui.paper.surfaceLive, false);
assert.equal(ui.paper.textureLive, false);
assert.equal(report.persistence.enabled, true);
assert.equal(report.persistence.restored, restored);
if (restored) assert.equal(report.persistence.written, 0);
else assert(report.persistence.written > 0);
assert.equal(report.settingsPersistence.restored, restored);
for (const store of [report.persistence, report.settingsPersistence]) {
  assert.equal(store.threadJoined, true);
  assert.equal(store.savedLatest, true);
  assert.equal(store.readError, null);
  assert.equal(store.writeError, null);
}
assert(report.cleanup.piano.loaded >= 2);
console.log(`PASS native ${report.qa.mode}: Rust samples, real controls, track recording/playback/reopen and complete ownership return.`);
