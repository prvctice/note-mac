// Read-only checks of the real widget -> host -> callback -> saved-settings path.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
await import('./verify.mjs');
const [reportPath, , settingsPath] = process.argv.slice(2);
const report = JSON.parse(readFileSync(reportPath, 'utf8'));
assert(['Mixer', 'MixerRestore'].includes(report.qa.mode));
const restored = report.qa.mode.endsWith('Restore');
const ui = report.window.ui;
assert(report.device.hardMuted && !report.device.monitorEnabled);
assert.equal(report.completion.reason, 'window-close');
assert.equal(ui.closeRequests, 1);
assert.equal(ui.noteOns, 1);
assert.equal(ui.noteOffs, 1);
assert.equal(ui.pointerCaptures, 0);
assert.equal(ui.layout.mixerOpen, true);
assert.equal(ui.layout.tracksOpen, false);
assert.equal(ui.layout.soundOpen, false);
if (ui.layout.mixer.meterReads !== undefined) {
  assert.equal(report.cleanup.metersRequested, false);
  assert.equal(ui.layout.mixer.metering, false, 'Closing cancels the display subscription.');
  if (ui.layout.reducedMotion) assert.equal(ui.layout.mixer.meterReads, 0);
  else {
    assert(ui.layout.mixer.meterReads > 1, 'The real audio callback must update the visible meters.');
    for (const strip of [0,2]) assert(Number.isFinite(ui.layout.mixer.meterMaxPeak[strip]));
    assert.equal(ui.layout.mixer.meterMaxPeak[1], null, 'The unused second track is silent.');
  }
}
const mixer = report.graph.mixer;
assert.equal(mixer.track0.level, -12);
assert(Math.abs(mixer.track1.pan - .35) < 1e-9);
assert.equal(mixer.master.low, 6);
assert.equal(mixer.master.pan, undefined);
assert.deepEqual(ui.layout.mixer.values, mixer);
const viewport = ui.layout.mixer.viewport;
for (const reset of ui.layout.mixer.resets) {
  assert(reset.y >= viewport.y && reset.y + reset.height <= viewport.y + viewport.height,
    'At the default window size all controls, including Reset, must be visible.');
}
const commands = report.commands.filter(c => c.intent.kind === 'mixer-control');
if (restored) {
  const initial = commands.filter(c => c.intent.operation === 'strips' && c.intent.initial);
  assert.equal(initial.length, 1);
  assert.equal(commands.filter(c => c.intent.operation === 'strip').length, 0);
  const firstVoice = report.commands.findIndex(c => ['start', 'pending-piano'].includes(c.intent.kind));
  assert(report.commands.indexOf(initial[0]) < firstVoice, 'Saved controls apply before the first note.');
} else {
  const strips = commands.filter(c => c.intent.operation === 'strip');
  for (const [strip, field, value] of [[0, 0, 10 ** (-12 / 20)], [1, 1, .35], [2, 2, 6]]) {
    assert(strips.some(c => c.intent.strip === strip && c.intent.field === field && Math.abs(c.intent.value - value) < 1e-9));
  }
}
for (const store of [report.persistence, report.settingsPersistence]) {
  assert.equal(store.enabled, true);
  assert.equal(store.threadJoined, true);
  assert.equal(store.savedLatest, true);
  assert.equal(store.readError, null);
  assert.equal(store.writeError, null);
}
if (restored) assert.equal(report.settingsPersistence.restored, true);
if (settingsPath) {
  const settings = JSON.parse(readFileSync(settingsPath, 'utf8'));
  for (const [name, values] of Object.entries(mixer)) for (const [key, value] of Object.entries(values)) assert.equal(settings.mixer[name][key], value);
  assert.equal(settings.schemaVersion, 5);
}
console.log(`PASS native ${report.qa.mode}: visible mixer controls, captured music, ordered render changes, saved values and complete shutdown.`);
